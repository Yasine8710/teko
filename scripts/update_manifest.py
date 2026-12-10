"""Writes latest.json for the Teko updater next to the signed installer.

Usage (repo root, after an installer build with the signing key set):
    python scripts/update_manifest.py 0.19.0 "Short notes"
Then upload the installer, its .sig, latest.json and teko_<version>.pdb to the GitHub release
v<version>. The PDB names the functions in a hang.dmp or crash dump from that build (#188).
"""
import datetime
import json
import pathlib
import shutil
import sys

REPO = "Yasine8710/teko"
NSIS = pathlib.Path("src/target/release/bundle/nsis")
PDB = pathlib.Path("src/target/release/teko.pdb")


def manifest(version: str, notes: str, signature: str, now: datetime.datetime) -> dict:
    exe = f"Teko_{version}_x64-setup.exe"
    return {
        "version": version,
        "notes": notes,
        "pub_date": now.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": {
            "windows-x86_64": {
                "signature": signature.strip(),
                "url": f"https://github.com/{REPO}/releases/download/v{version}/{exe}",
            }
        },
    }


def main() -> None:
    version, notes = sys.argv[1], (sys.argv[2] if len(sys.argv) > 2 else "")
    sig = NSIS / f"Teko_{version}_x64-setup.exe.sig"
    if not sig.exists():
        sys.exit(f"{sig} missing: build the installer with TAURI_SIGNING_PRIVATE_KEY set")
    if not PDB.exists():
        sys.exit(f"{PDB} missing: the release build must keep it (#188)")
    print(shutil.copyfile(PDB, NSIS / f"teko_{version}.pdb"))
    now = datetime.datetime.now(datetime.timezone.utc)
    out = NSIS / "latest.json"
    out.write_text(json.dumps(manifest(version, notes, sig.read_text(), now), indent=2))
    print(out)


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        m = manifest("1.2.3", "n", "sig\n", datetime.datetime(2026, 1, 2, tzinfo=datetime.timezone.utc))
        w = m["platforms"]["windows-x86_64"]
        assert w["signature"] == "sig" and m["pub_date"] == "2026-01-02T00:00:00Z"
        assert w["url"].endswith("/v1.2.3/Teko_1.2.3_x64-setup.exe"), w["url"]
        print("ok")
    else:
        main()
