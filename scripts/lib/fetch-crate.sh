# Sourced by scripts/vendor-*.sh. Downloads one published crate and checks it against the
# SHA-256 that the crates.io index records for that version, as Cargo does for registry crates.
# Usage: fetch_crate <name> <version> <output>
fetch_crate() {
    local name="$1" version="$2" output="$3" lower path expected actual
    lower="$(printf '%s' "$name" | tr '[:upper:]' '[:lower:]')"
    case "${#lower}" in
        1) path="1/$lower" ;;
        2) path="2/$lower" ;;
        3) path="3/${lower:0:1}/$lower" ;;
        *) path="${lower:0:2}/${lower:2:2}/$lower" ;;
    esac
    expected="$(curl -fsSL "https://index.crates.io/$path" | python3 -c '
import json, sys
version = sys.argv[1]
for line in sys.stdin:
    entry = json.loads(line)
    if entry["vers"] == version:
        print(entry["cksum"])
        break
' "$version")"
    if [[ ! "$expected" =~ ^[0-9a-f]{64}$ ]]; then
        echo "$name $version is not in the crates.io index" >&2
        return 1
    fi
    curl -fsSL "https://static.crates.io/crates/$name/$name-$version.crate" -o "$output"
    actual="$(python3 -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$output")"
    if [[ "$actual" != "$expected" ]]; then
        echo "$name-$version.crate does not match the crates.io index checksum" >&2
        rm -f "$output"
        return 1
    fi
}
