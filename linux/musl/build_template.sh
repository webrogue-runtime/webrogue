set -eu
exec python3 "$(dirname "$0")/../../scripts/build_linux_template.py" musl "$@"
