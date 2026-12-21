"""Transcribe the worker's mono 16 kHz PCM file without external decoders."""
import sys
import wave

import numpy as np
from pywhispercpp.model import Model
from pywhispercpp.utils import output_srt

with wave.open(sys.argv[2], "rb") as stream:
    if (stream.getnchannels(), stream.getsampwidth(), stream.getframerate()) != (1, 2, 16000):
        raise ValueError("Expected mono PCM16 at 16 kHz")
    samples = np.frombuffer(stream.readframes(stream.getnframes()), dtype="<i2")
model = Model(sys.argv[1], language="auto", print_progress=False)
output_srt(model.transcribe(samples.astype(np.float32) / 32768), "speech.srt")
