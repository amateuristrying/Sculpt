"""Generate local stress fixtures for evaluation.

Uses pinned TripoSR examples when present, and always generates deterministic
synthetic geometric stress fixtures covering all edge-case categories. Outputs
remain in the ignored `backend/outputs/edge-fixtures/` folder.
"""
from pathlib import Path
from sculpt_eval.edge_corpus import generate_edge_fixtures

PROJECT = Path(__file__).resolve().parents[2]
OUTPUT = PROJECT / 'backend/outputs/edge-fixtures'
SOURCE = PROJECT / '.sculpt-runtime/TripoSR/examples'


def main():
    source_dir = SOURCE if SOURCE.is_dir() else None
    generate_edge_fixtures(OUTPUT, source_dir=source_dir)
    print(OUTPUT / 'manifest.json')


if __name__ == '__main__':
    main()
