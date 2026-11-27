from unittest.mock import Mock

import pytest
from requests import Response
from requests.exceptions import ChunkedEncodingError, HTTPError, Timeout

import download_models


@pytest.fixture
def retry_clock(monkeypatch):
    clock = Mock()
    monkeypatch.setattr(download_models.time, 'sleep', clock)
    return clock


def test_interrupted_download_reuses_pinned_request_and_partial_file(tmp_path, retry_clock):
    partial = tmp_path / 'weights.incomplete'
    partial.write_bytes(b'first part')
    attempts = []
    def download(repo, name, **kwargs):
        attempts.append((repo, name, kwargs))
        assert partial.read_bytes() == b'first part'
        if len(attempts) == 1:
            raise ChunkedEncodingError('Disconnected mid-body')
        return tmp_path / name
    result = download_models.download_with_retry(download, 'engine/repo', 'model.ckpt',
        revision='pinned-revision', local_dir=tmp_path, progress_value=58)
    assert result == tmp_path / 'model.ckpt'
    assert attempts[0] == attempts[1]
    retry_clock.assert_called_once_with(2)


def test_repeated_timeouts_are_bounded(retry_clock):
    download = Mock(side_effect=Timeout('Offline'))
    with pytest.raises(Timeout):
        download_models.download_with_retry(download, progress_value=50)
    assert download.call_count == 3
    assert [call.args[0] for call in retry_clock.call_args_list] == [2, 4]


@pytest.mark.parametrize('status,retried', [(401, False), (403, False), (404, False), (429, True), (503, True)])
def test_only_transient_http_errors_retry(status, retried, retry_clock):
    response = Response()
    response.status_code = status
    error = HTTPError('Download failed', response=response)
    download = Mock(side_effect=[error, 'ready'])
    if retried:
        assert download_models.download_with_retry(download, progress_value=58) == 'ready'
    else:
        with pytest.raises(HTTPError):
            download_models.download_with_retry(download, progress_value=58)
        retry_clock.assert_not_called()


def test_checksum_failure_is_not_retried(retry_clock):
    download = Mock(side_effect=ValueError('Checksum mismatch'))
    with pytest.raises(ValueError):
        download_models.download_with_retry(download, progress_value=92)
    assert download.call_count == 1
    retry_clock.assert_not_called()


def test_configure_environment_strips_hf_mirror_override_and_disables_telemetry(tmp_path, monkeypatch):
    from sculpt_backend.config import configure_environment
    import os

    monkeypatch.setenv('HF_ENDPOINT', 'https://hf-mirror.example.com')
    configure_environment(tmp_path, offline=False)
    assert 'HF_ENDPOINT' not in os.environ
    assert os.environ['HF_HUB_DISABLE_TELEMETRY'] == '1'
    assert os.environ['DO_NOT_TRACK'] == '1'


def test_verify_artifact_checksum_discards_corrupt_file(tmp_path):
    weight = tmp_path / 'model.ckpt'
    weight.write_bytes(b'corrupt-weight-bytes')
    with pytest.raises(ValueError, match='Checksum mismatch'):
        download_models.verify_artifact_checksum(weight, '0' * 64, 'models/triposr/model.ckpt')
    assert not weight.exists()


def test_install_source_rejects_symlink_entries_and_corrupt_partial_archive(tmp_path, monkeypatch):
    import io
    import tarfile
    import setup_runtime

    # 1. Corrupt download is discarded at .part without creating source.tar.gz
    bad_tar = io.BytesIO(b'not-a-valid-tar')
    monkeypatch.setattr(setup_runtime.urllib.request, 'urlopen', lambda *_a, **_kw: io.BytesIO(bad_tar.getvalue()))
    with pytest.raises(ValueError, match='checksum'):
        setup_runtime.install_source(tmp_path)
    assert not (tmp_path / 'source.tar.gz').exists()
    assert not (tmp_path / 'source.tar.gz.part').exists()

    # 2. Archive containing a symlink is rejected even if archive checksum matches
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode='w:gz') as tf:
        sym = tarfile.TarInfo(f'TripoSR-{setup_runtime.UPSTREAM_REVISION}/evil_link')
        sym.type = tarfile.SYMTYPE
        sym.linkname = '/etc/passwd'
        tf.addfile(sym)
    archive_bytes = buf.getvalue()
    (tmp_path / 'source.tar.gz').write_bytes(archive_bytes)
    monkeypatch.setitem(setup_runtime.SPEC, 'sourceArchiveSha256', setup_runtime.checksum(tmp_path / 'source.tar.gz'))
    with pytest.raises(ValueError, match='Unsafe link entry'):
        setup_runtime.install_source(tmp_path)
