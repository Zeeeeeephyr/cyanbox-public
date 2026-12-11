"""Build a shared Debian 13 minbase and the OCI layers used by templates.json."""
import argparse
import json
import pathlib
import subprocess
import tempfile

root = pathlib.Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("templates", nargs="*")
parser.add_argument("--engine", choices=("podman", "docker"), default="docker",
                    help="container image builder (Docker uses debian:13-slim as the shared base)")
parser.add_argument("--export-dir", type=pathlib.Path,
                    help="also export each built image as an OCI archive for /api/v1/images/import")
args = parser.parse_args()
templates = json.loads((root / "templates.json").read_text())
known = {t["id"] for t in templates}
if set(args.templates) - known:
    parser.error("Unknown template")
selected_images = {t["image"] for t in templates if t["id"] in args.templates}
selected_for_image = {
    image: [t["id"] for t in templates if t["image"] == image and t["id"] in args.templates]
    for image in selected_images
}

with tempfile.TemporaryDirectory() as tmp:
    base = pathlib.Path(tmp) / "base.tar"
    if args.engine == "podman":
        subprocess.run(["mmdebstrap", "--variant=minbase", "--architectures=amd64",
                        "trixie", str(base), "https://deb.debian.org/debian"], check=True)
        subprocess.run(["podman", "import", str(base), "cyanbox/minbase:13"], check=True)
    else:
        has_base = subprocess.run(
            ["docker", "image", "inspect", "cyanbox/minbase:13"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        ).returncode == 0
        if not has_base:
            subprocess.run(["docker", "pull", "--platform", "linux/amd64", "debian:13-slim"], check=True)
            subprocess.run(["docker", "tag", "debian:13-slim", "cyanbox/minbase:13"], check=True)
    has_shared_base = subprocess.run(
        [args.engine, "image", "inspect", "cyanbox/base:13"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    ).returncode == 0
    if not has_shared_base:
        base_recipe = pathlib.Path(tmp) / "BaseContainerfile"
        base_recipe.write_text(
            "FROM cyanbox/minbase:13\nENV DEBIAN_FRONTEND=noninteractive\n"
            "RUN apt-get update && apt-get install -y --no-install-recommends "
            "socat fonts-wqy-microhei fontconfig ca-certificates && rm -rf /var/lib/apt/lists/*\n"
        )
        pull = "--pull=never" if args.engine == "podman" else "--pull=false"
        subprocess.run([args.engine, "build", pull, "-f", str(base_recipe), "-t", "cyanbox/base:13", str(root)], check=True)
    seen = set()
    for t in templates:
        if args.templates and t["image"] not in selected_images or t["image"] in seen:
            continue
        seen.add(t["image"])
        recipe = pathlib.Path(tmp) / "Containerfile"
        suckless_builder = ""
        suckless_install = ""
        if t["id"] in {"dwm", "chromium", "kiosk"}:
            suckless_builder = (
                "FROM cyanbox/minbase:13 AS suckless-build\n"
                "ENV DEBIAN_FRONTEND=noninteractive\n"
                "RUN apt-get update && apt-get install -y --no-install-recommends "
                "build-essential pkg-config libx11-dev libxft-dev libxinerama-dev libxrender-dev "
                "libxext-dev libxrandr-dev libimlib2-dev libfontconfig1-dev libfreetype-dev libcrypt-dev "
                "&& rm -rf /var/lib/apt/lists/*\n"
                "COPY opt/cyanbox/suckless/ /tmp/cyanbox-suckless/\n"
                "RUN make -C /tmp/cyanbox-suckless/dwm install && "
                "make -C /tmp/cyanbox-suckless/st install && "
                "make -C /tmp/cyanbox-suckless/slock install\n"
            )
            suckless_install = (
                "COPY --from=suckless-build /usr/local/bin/dwm /usr/local/bin/dwm\n"
                "COPY --from=suckless-build /usr/local/bin/st /usr/local/bin/st\n"
                "COPY --from=suckless-build /usr/local/bin/slock /usr/local/bin/slock\n"
            )
        recipe.write_text(
            suckless_builder
            + "FROM cyanbox/base:13\nENV DEBIAN_FRONTEND=noninteractive\n"
            + "RUN apt-get update && apt-get install -y --no-install-recommends "
            + " ".join([p for p in t["packages"] if p not in {"socat", "fonts-wqy-microhei", "fontconfig"}])
            + " && rm -rf /var/lib/apt/lists/*\n"
            + suckless_install
            + "COPY . /\n"
            + "RUN chmod +x /usr/local/bin/cyan-* && /usr/local/bin/cyan-prepare " + t["id"] + "\n"
            + "".join("ENV " + k + "=" + v + "\n" for k, v in t["env"].items())
            + "CMD " + json.dumps(t["command"]) + "\n"
        )
        pull = "--pull=never" if args.engine == "podman" else "--pull=false"
        subprocess.run([args.engine, "build", pull, "-f", str(recipe), "-t", t["image"], str(root)], check=True)
        if args.export_dir:
            args.export_dir.mkdir(parents=True, exist_ok=True)
            export_id = (t["id"] if not args.templates or t["id"] in args.templates
                         else selected_for_image[t["image"]][0])
            archive = args.export_dir / f"{export_id}.tar"
            save = [args.engine, "save"]
            if args.engine == "podman":
                save += ["--format", "oci-archive"]
            subprocess.run(save + ["--output", str(archive), t["image"]], check=True)
            print(f"Import with archive={export_id} reference={t['image']}")
