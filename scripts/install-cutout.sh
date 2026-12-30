#!/usr/bin/env bash
set -euo pipefail
dir="${XDG_DATA_HOME:-$HOME/.local/share}/freefall/cutout-env"
mkdir -p "$(dirname "$dir")"
if [[ ! -x "$dir/bin/python" ]]; then uv venv --python 3.12 "$dir"; fi
# Only use the native converter. Importing the pnnx Python package pulls in torch.
uv pip install --python "$dir/bin/python" --no-deps ncnn==1.0.20261020 numpy==2.6.0 pnnx==20261020
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl --fail --location --retry 2 https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx -o u2netp.onnx
echo "309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8  u2netp.onnx" | sha256sum -c -
OMP_NUM_THREADS=1 "$dir"/lib/python*/site-packages/pnnx/pnnx u2netp.onnx 'inputshape=[1,3,320,320]'
install -m 644 u2netp.ncnn.{param,bin} "$dir/"
