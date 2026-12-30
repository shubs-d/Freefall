#!/usr/bin/env bash
# Install the native module separately from the Python environment.
set -euo pipefail
data="${XDG_DATA_HOME:-$HOME/.local/share}/freefall"
python="$data/speech-env/bin/python"
if [[ ! -x "$python" ]] || ! "$python" -I -c 'import importlib.metadata as m; assert m.version("pywhispercpp") == "1.5.3"'; then
    echo "Install the Freefall speech environment from README.md before enabling CUDA." >&2
    exit 1
fi
arch=$(nvidia-smi --id=0 --query-gpu=compute_cap --format=csv,noheader | tr -d '. ')
[[ "$arch" =~ ^[0-9]{2,3}$ ]] || exit 1
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
curl -fsSL https://files.pythonhosted.org/packages/da/12/d7a608a39bfce8838481288896e79cfc5510a9f3d6f8cb13959c2f149f75/pywhispercpp-1.5.3.tar.gz -o "$work/src.tar.gz"
echo "0f87758e81e9e4d5232d483d58cec13fc3a431e0d1734131db9f9c1b2269c35d  $work/src.tar.gz" | sha256sum -c -
tar -xzf "$work/src.tar.gz" -C "$work"
cmake -S "$work/pywhispercpp-1.5.3" -B "$work/build" \
    -DCMAKE_BUILD_TYPE=Release -DPython_EXECUTABLE="$python" \
    -DGGML_CUDA=ON -DCMAKE_CUDA_ARCHITECTURES="$arch" -DGGML_NATIVE=OFF \
    -DBUILD_SHARED_LIBS=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
    -DWHISPER_BUILD_EXAMPLES=OFF -DWHISPER_BUILD_TESTS=OFF
cmake --build "$work/build" --target _pywhispercpp -j "${JOBS:-4}"
dest="$data/speech-cuda/native"
mkdir -p "$dest"
install -m 755 "$work"/build/_pywhispercpp.*.so "$work/_pywhispercpp.so"
"$python" -I -c 'import sys; sys.path.insert(0,sys.argv[1]); import _pywhispercpp as m; assert m.__file__.startswith(sys.argv[1]+"/")' "$work"
install -m 755 "$work/_pywhispercpp.so" "$dest/_pywhispercpp.so.new"
mv "$dest/_pywhispercpp.so.new" "$dest/_pywhispercpp.so"
