#!/usr/bin/env python3
"""앱에 들어가는 Rust 라이브러리의 이름, 버전, 라이선스 문구를 한 파일로 모은다.

사용법: python3 licenses.py <결과 파일> [대상]
대상을 주지 않으면 macOS(애플 실리콘)의 라이브러리를 모은다.
"""
import json
import pathlib
import subprocess
import sys

TARGET = sys.argv[2] if len(sys.argv) > 2 else "aarch64-apple-darwin"
NAMES = ("license", "licence", "copying", "unlicense", "notice", "copyright")


def cargo(*args):
    return subprocess.run(["cargo", *args], check=True, capture_output=True, text=True).stdout


def main(out):
    # 실행에 쓰는 의존성만 고른다(시험용 의존성은 빠진다).
    used = set()
    tree = cargo("tree", "--offline", "-p", "KCapture", "-e", "normal", "--target", TARGET, "--prefix", "none", "--format", "{p}")
    for line in tree.splitlines():
        parts = line.split()
        if len(parts) >= 2:
            used.add((parts[0], parts[1].removeprefix("v")))
    metadata = json.loads(cargo("metadata", "--offline", "--format-version", "1", "--filter-platform", TARGET))
    packages = sorted(
        (p for p in metadata["packages"] if p["source"] and (p["name"], p["version"]) in used),
        key=lambda p: (p["name"].lower(), p["version"]),
    )
    if not packages:
        sys.exit("라이브러리 목록이 비어 있습니다")
    listing, texts, missing = [], {}, []
    for p in packages:
        name = f"{p['name']} {p['version']}"
        source = p.get("repository") or f"https://crates.io/crates/{p['name']}"
        listing.append(f"- {name} · {p['license'] or '라이선스 파일 참고'} · {source}")
        folder = pathlib.Path(p["manifest_path"]).parent
        files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(NAMES))
        if p.get("license_file"):
            files.append(folder / p["license_file"])
        if not files:
            missing.append(name)
        for f in files:
            body = f.read_text(encoding="utf-8", errors="replace").strip()
            texts.setdefault(body, []).append(f"{name} ({f.name})")
    lines = [
        "K캡처에 들어 있는 Rust 라이브러리",
        "",
        f"라이브러리 {len(packages)}개입니다. 각 라이브러리의 소스는 적힌 주소에서 받을 수 있습니다.",
        "",
        *listing,
    ]
    if missing:
        lines += ["", "아래 라이브러리는 배포 파일에 라이선스 문구가 없어 위에 적은 라이선스 이름과 소스 주소로 알립니다.", *(f"- {n}" for n in missing)]
    lines += ["", "라이선스 문구"]
    for body, owners in texts.items():
        lines += ["", "=" * 72, *owners, "=" * 72, body]
    pathlib.Path(out).write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"라이브러리 {len(packages)}개, 문구 {len(texts)}종, 문구 파일 없음 {len(missing)}개")


if __name__ == "__main__":
    main(sys.argv[1])
