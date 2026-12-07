"""Sculpt's real-photo evaluation CLI. Run --help for the four stages."""
import argparse
from pathlib import Path

from sculpt_eval.dataset import DEFAULT_MANIFEST, fetch_photos


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    fetch = commands.add_parser('fetch', help='Download and hash-check the CC0 photos (network required)')
    fetch.add_argument('--manifest', type=Path, default=DEFAULT_MANIFEST)
    run = commands.add_parser('run', help='Reconstruct the whole set sequentially with an explicit local device')
    run.add_argument('--manifest', type=Path, default=DEFAULT_MANIFEST)
    run.add_argument('--output', type=Path, required=True)
    run.add_argument('--quality', choices=['draft', 'balanced', 'high'], default='balanced')
    run.add_argument('--device', choices=['mps', 'cpu'], default='mps', help='MPS by default; CPU is an explicit evaluation option, never an automatic fallback')
    run.add_argument('--case', action='append', dest='case_ids', help='Run only this case; repeat to select several. Missing cases stay visible in comparisons.')
    run.add_argument('--masks', type=Path, help='Use saved source-coordinate grayscale masks: DIRECTORY/case-id/mask.png')
    reference = commands.add_parser('reference', help='Freeze baseline foreground masks and estimated photo cameras')
    reference.add_argument('--run', type=Path, required=True)
    reference.add_argument('--output', type=Path, required=True)
    compare = commands.add_parser('compare', help='Render both runs at four angles and create an offline HTML comparison')
    compare.add_argument('--left', type=Path, required=True)
    compare.add_argument('--right', type=Path, required=True)
    compare.add_argument('--reference', type=Path, required=True)
    compare.add_argument('--output', type=Path, required=True)
    edge = commands.add_parser('edge-fixtures', help='Generate deterministic local edge-case stress inputs (offline)')
    edge.add_argument('--output', type=Path, default=Path('backend/outputs/edge-fixtures'))
    edge.add_argument('--source-dir', type=Path, default=None)
    bench = commands.add_parser('benchmark-report', help='Aggregate one or more evaluation runs into JSON/Markdown/HTML benchmark reports')
    bench.add_argument('--run', type=Path, action='append', dest='runs', required=True)
    bench.add_argument('--output', type=Path, required=True)
    bench.add_argument('--reviews', type=Path, default=None)
    bench.add_argument('--render-multiview', action='store_true')
    args = parser.parse_args()
    if args.command == 'fetch':
        fetch_photos(args.manifest)
    elif args.command == 'run':
        from sculpt_eval.runner import run
        return run(args.manifest, args.output, args.quality, args.masks, args.device, args.case_ids)
    elif args.command == 'reference':
        from sculpt_eval.report import make_reference
        make_reference(args.run, args.output)
    elif args.command == 'edge-fixtures':
        from sculpt_eval.edge_corpus import generate_edge_fixtures
        generate_edge_fixtures(args.output, source_dir=args.source_dir)
    elif args.command == 'benchmark-report':
        from sculpt_eval.benchmark_report import build_benchmark_report
        build_benchmark_report(args.runs, args.output, reviews_path=args.reviews, render_multiview=args.render_multiview)
    else:
        from sculpt_eval.report import compare
        compare(args.left, args.right, args.reference, args.output)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
