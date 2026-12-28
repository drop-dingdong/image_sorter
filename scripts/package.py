"""Build and check one native Image Sorter package. Requires Python 3.12+."""

import hashlib
import io
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = sys.platform == "win32"
MAC = sys.platform == "darwin"
PROGRAM = "image_sorter.exe" if WINDOWS else "image_sorter"
APP = Path("Image Sorter.app")
EXECUTABLE = APP / "Contents" / "MacOS" / PROGRAM if MAC else Path(PROGRAM)


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, timeout=120).decode().strip()


def include_demo(folder):
    # A user may have added private photos to their working copy of test_dir.
    data = subprocess.check_output(
        ["git", "archive", "--format=zip", "HEAD", "test_dir"], cwd=ROOT, timeout=120)
    with zipfile.ZipFile(io.BytesIO(data)) as demo:
        demo.extractall(folder)


def supplemental_licenses(name, license_id):
    if "Apache-2.0" in license_id:
        return ["Apache-2.0"]
    if license_id in ("BSL-1.0", "CC0-1.0"):
        return [license_id]
    if name == "dispatch":
        return ["objc2"]
    if name.startswith("objc") or name == "block2":
        return ["objc2", "objc2-notes"]
    if name == "pulp-wasm-simd-flag":
        return ["pulp"]
    if name == "simd_helpers":
        return [name]
    raise RuntimeError(f"Check license for {name} ({license_id}) before packaging")


def notices(packages, dest):
    """Include Cargo attribution and the license files shipped with the crates."""
    with dest.open("w", encoding="utf-8") as file:
        supplements = set()
        for pkg in sorted(packages, key=lambda p: (p["name"], p["version"])):
            if pkg["source"] is None:
                continue
            name, version = pkg["name"], pkg["version"]
            print(f"\n=== {name} {version} ({pkg['license']}) ===", file=file)
            print(f"https://crates.io/crates/{name}/{version}", file=file)
            print(f"Source: https://crates.io/api/v1/crates/{name}/{version}/download", file=file)
            folder = Path(pkg["manifest_path"]).parent
            files = set()
            for entry in folder.iterdir():
                if entry.name.lower().startswith(("license", "licence", "notice", "copying")):
                    if entry.is_dir():
                        files.update(p for p in entry.rglob("*") if p.is_file())
                    else:
                        files.add(entry)
            if pkg["license_file"]:
                files.add(folder / pkg["license_file"])
            if not files:
                refs = supplemental_licenses(name, pkg["license"] or "")
                supplements.update(refs)
                print("See supplemental texts:", ", ".join(refs), file=file)
            if name == "epaint_default_fonts":
                files.update((folder / "fonts").glob("*.txt"))
            for path in sorted(files):
                print(f"\n--- {path.relative_to(folder).as_posix()} ---", file=file)
                print(path.read_text(encoding="utf-8", errors="replace"), file=file)
        for label in sorted(supplements):
            print(f"\n=== Supplemental text: {label} ===", file=file)
            path = ROOT / "docs" / "licenses" / f"{label}.txt"
            print(path.read_text(encoding="utf-8"), file=file)


def mac_bundle(folder, version):
    # Apple bundle versions are numeric. Keep the full beta version in Help and BUILD.txt.
    numeric = version.split("-")[0]
    info = {
        "CFBundleIdentifier": "io.github.drop-dingdong.image-sorter",
        "CFBundleExecutable": PROGRAM,
        "CFBundleName": "Image Sorter",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": numeric,
        "CFBundleVersion": numeric,
        "NSHighResolutionCapable": True,
    }
    (folder / APP / "Contents" / "Info.plist").write_bytes(plistlib.dumps(info))
    subprocess.run(["codesign", "--force", "--sign", "-", folder / APP], check=True)


def portable_permissions(entry):
    # The archive should not inherit the builder's login, group or umask.
    entry.uid = entry.gid = 0
    entry.uname = entry.gname = ""
    entry.mode = 0o755 if entry.isdir() or Path(entry.name).name == PROGRAM else 0o644
    return entry


def archive_and_check(folder, archive, version):
    # Only extract the archive generated here, in a new directory.
    unpacked = folder.parent / "unpacked"
    unpacked.mkdir()
    if MAC:
        subprocess.run(["ditto", "-c", "-k", "--keepParent", folder, archive], check=True)
        subprocess.run(["ditto", "-x", "-k", archive, unpacked], check=True)
    elif WINDOWS:
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
            for path in folder.rglob("*"):
                if path.is_file():
                    z.write(path, path.relative_to(folder.parent))
        with zipfile.ZipFile(archive) as z:
            z.extractall(unpacked)
    else:
        with tarfile.open(archive, "w:gz") as tar:
            tar.add(folder, arcname=folder.name, filter=portable_permissions)
        with tarfile.open(archive) as tar:
            tar.extractall(unpacked, filter="data")

    restored = unpacked / folder.name
    for path in folder.rglob("*"):
        if path.is_file() and (restored / path.relative_to(folder)).read_bytes() != path.read_bytes():
            raise RuntimeError(f"Archive content mismatch: {path.name}")
    if MAC:
        subprocess.run(["codesign", "--verify", "--strict", restored / APP], check=True)
    binary = restored / EXECUTABLE
    if output(binary, "--version") != f"Image Sorter {version}":
        raise RuntimeError("The packaged binary does not match Cargo.toml")
    if sys.platform == "linux" and os.environ.get("GITHUB_ACTIONS") == "true":
        subprocess.run(["xvfb-run", "-a", sys.executable, ROOT / "tests/x11_smoke.py", binary],
                       check=True, timeout=90)


def main():
    compiler = output("rustc", "-vV")
    host = next(line.removeprefix("host: ") for line in compiler.splitlines()
                if line.startswith("host: "))
    if sys.platform not in {"linux", "win32", "darwin"}:
        raise SystemExit(f"Unsupported packaging host: {host}")
    build = subprocess.run(
        ["cargo", "build", "--release", "--locked", "--message-format=json-render-diagnostics"],
        cwd=ROOT, check=True, stdout=subprocess.PIPE,
    )
    artifacts = (json.loads(line) for line in build.stdout.splitlines())
    binary = next(Path(a["executable"]) for a in artifacts
                  if a.get("executable") and a["target"]["name"] == "image_sorter")
    metadata = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1",
                                 "--filter-platform", host))
    project = next(p for p in metadata["packages"] if p["id"] == metadata["resolve"]["root"])
    version = project["version"]
    target = Path(metadata["target_directory"])
    if binary != target / "release" / PROGRAM:
        raise SystemExit(f"Expected a native release build, got {binary}")
    name = f"image_sorter-{version}-{host}"
    filename = name + (".tar.gz" if sys.platform == "linux" else ".zip")
    dist = target / "packages"
    dist.mkdir(exist_ok=True)
    commit = output("git", "rev-parse", "HEAD")
    if output("git", "status", "--porcelain"):
        commit += " (modified working tree)"
    with tempfile.TemporaryDirectory(dir=dist) as temp:
        folder = Path(temp) / name
        program = folder / EXECUTABLE
        program.parent.mkdir(parents=True)
        shutil.copy2(binary, program)
        if MAC:
            mac_bundle(folder, version)
        shutil.copyfile(ROOT / "docs/quick-start.txt", folder / "README.txt")
        shutil.copyfile(ROOT / "LICENSE", folder / "LICENSE")
        for guide in ("user-guide.md", "user-guide.en.md"):
            shutil.copyfile(ROOT / "docs" / guide, folder / guide)
        include_demo(folder)
        (folder / "BUILD.txt").write_text(
            f"Image Sorter {version}\n{commit}\n{compiler}\n", encoding="utf-8")
        notices(metadata["packages"], folder / "THIRD-PARTY.txt")
        archive = Path(temp) / filename
        archive_and_check(folder, archive, version)
        checksum = hashlib.sha256(archive.read_bytes()).hexdigest()
        archive.replace(dist / filename)

    line = f"{checksum}  {filename}\n"
    (dist / (filename + ".sha256")).write_text(line, encoding="ascii")
    print(dist / filename)
    print(line)
    if os.environ.get("GITHUB_ACTIONS") == "true":
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as file:
            print(f"archive={(dist / filename).as_posix()}", file=file)
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as file:
            print(f"### {filename}\n\nSHA-256 `{checksum}`", file=file)


if __name__ == "__main__":
    main()
