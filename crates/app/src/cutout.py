"""Run a user-selected U²-Net model in the network-denied local worker."""
import sys
import numpy as np
import onnxruntime as ort
from PIL import Image, ImageOps

model, source, destination = sys.argv[1:]
session = ort.InferenceSession(model, providers=["CPUExecutionProvider"])
image = ImageOps.exif_transpose(Image.open(source)).convert("RGBA")
x = np.asarray(image.convert("RGB").resize((320, 320)), dtype=np.float32) / 255
x = (x - [0.485, 0.456, 0.406]) / [0.229, 0.224, 0.225]
feed = {session.get_inputs()[0].name: x.transpose(2, 0, 1)[None].astype(np.float32)}
mask = session.run(None, feed)[0].squeeze()
if not np.isfinite(mask).all() or float(mask.max() - mask.min()) < 1e-6:
    raise ValueError("Empty mask")
alpha = (mask - mask.min()) / (mask.max() - mask.min())
alpha = Image.fromarray((alpha * 255).astype("uint8")).resize(image.size)
image.putalpha(Image.fromarray(np.minimum(np.asarray(image.getchannel("A")), np.asarray(alpha))))
image.save(destination)
