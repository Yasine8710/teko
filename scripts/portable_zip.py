"""Builds Teko-Portable-<version>.zip, Teko without an installer (#267).

Usage (repo root, after `npx @tauri-apps/cli@2 build` in src/app, so the release teko.exe exists):
    python scripts/portable_zip.py 0.65.0
Upload the zip to the GitHub release v<version> beside the installer: a portable copy's
"Update" opens this asset's address (app/src/updater.rs portable_url).

The zip holds teko.exe and portable.txt. portable.txt beside teko.exe makes Teko keep its
settings, chats and memory in data\\ next to it (teko_core::settings::portable_dir).
"""
import pathlib
import sys
import zipfile

EXE = pathlib.Path("src/target/release/teko.exe")
OUT = pathlib.Path("src/target/release/bundle/portable")

# Same name as teko_core::settings::PORTABLE_MARKER.
MARKER = "portable.txt"
MARKER_TEXT = (
    "This file makes Teko portable: settings, chats and memory stay in the data folder\r\n"
    "next to teko.exe. Delete this file to use the installed Teko's data in %APPDATA%\\Teko.\r\n"
    "AI keys are kept in Windows Credential Manager on each PC.\r\n"
    "To update, unzip the new Teko-Portable zip over this folder (data is kept).\r\n"
)


def zip_name(version: str) -> str:
    return f"Teko-Portable-{version}.zip"


def build(exe: pathlib.Path, out_dir: pathlib.Path, version: str) -> pathlib.Path:
    out_dir.mkdir(parents=True, exist_ok=True)
    out = out_dir / zip_name(version)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.write(exe, "Teko/teko.exe")
        z.writestr(f"Teko/{MARKER}", MARKER_TEXT)
    return out


def self_test() -> None:
    import tempfile

    with tempfile.TemporaryDirectory() as d:
        d = pathlib.Path(d)
        exe = d / "teko.exe"
        exe.write_bytes(b"MZ fake")
        out = build(exe, d / "out", "1.2.3")
        assert out.name == "Teko-Portable-1.2.3.zip", out.name
        with zipfile.ZipFile(out) as z:
            assert sorted(z.namelist()) == ["Teko/portable.txt", "Teko/teko.exe"], z.namelist()
            assert z.read("Teko/teko.exe") == b"MZ fake"
            assert b"data folder" in z.read("Teko/portable.txt")
    print("ok")


def main() -> None:
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    if not EXE.exists():
        sys.exit(f"{EXE} missing: build the release exe first")
    print(build(EXE, OUT, sys.argv[1]))


if __name__ == "__main__":
    main()
