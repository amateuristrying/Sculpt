import os
import sys

from .config import SPEC


def peak_process_memory_mb() -> float:
    """Return peak process memory in MiB portably across POSIX and Windows."""
    if os.name != "nt":
        import resource

        divisor = 1024 * 1024 if sys.platform == "darwin" else 1024
        return round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / divisor, 1)

    import psutil

    info = psutil.Process(os.getpid()).memory_info()
    peak_bytes = getattr(info, "peak_wset", None) or info.rss
    return round(peak_bytes / (1024 * 1024), 1)


def check_memory(quality, available_gb):
    profile = next((item for item in SPEC['qualities'] if item['id'] == quality), None)
    if profile is None:
        raise ValueError('Unknown geometry quality.')
    # Estimated peak use includes memory already held by the Python/Torch process.
    # Gate on remaining headroom, not the entire estimated peak a second time.
    needed = profile['minimumAvailableGb']
    if available_gb < needed:
        advice = 'Close other apps, then retry.' if quality == 'draft' else 'Close other apps or choose Draft, then retry.'
        raise ValueError(f'Only {available_gb:.2f} GB of memory is currently available; {quality.title()} needs at least {needed:.2f} GB of headroom. {advice}')
    return profile
