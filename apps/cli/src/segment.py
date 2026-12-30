"""Single image U2Netp inference. stdin RGBA, stdout foreground probability bytes."""
import sys
import numpy as np
import ncnn

if ncnn.get_gpu_count() < 1:
    raise RuntimeError("No Vulkan GPU")
pixels = np.frombuffer(sys.stdin.buffer.read(), dtype=np.uint8).reshape(320, 320, 4)
rgb = pixels[:, :, :3].astype(np.float32)
rgb /= max(float(rgb.max()), 1)
rgb -= [0.485, 0.456, 0.406]
rgb /= [0.229, 0.224, 0.225]
data = np.ascontiguousarray(rgb.transpose(2, 0, 1))
with ncnn.Net() as net:
    net.opt.num_threads = 1
    net.opt.use_vulkan_compute = True
    device = ncnn.get_default_gpu_index()
    print(f"Freefall cutout Vulkan device {device}", file=sys.stderr)
    net.set_vulkan_device(device)
    if net.load_param("u2netp.ncnn.param") or net.load_model("u2netp.ncnn.bin"):
        raise RuntimeError("Invalid model")
    if not net.opt.use_vulkan_compute:
        raise RuntimeError("Vulkan unavailable")
    with net.create_extractor() as ex:
        if ex.input("in0", ncnn.Mat(data)):
            raise RuntimeError("Input rejected")
        status, output = ex.extract("out0")
        if status:
            raise RuntimeError("Inference failed")
        mask = np.asarray(output).reshape(320, 320)
        if not np.isfinite(mask).all():
            raise RuntimeError("Invalid output")
        sys.stdout.buffer.write((np.clip((mask - 0.08) / 0.54, 0, 1) * 255).round().astype(np.uint8).tobytes())
