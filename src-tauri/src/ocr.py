"""离线识屏服务，输入长度 + PNG，输出每行文字的物理像素框。"""
import sys, struct, json, contextlib
with contextlib.redirect_stdout(sys.stderr):
    import cv2, numpy as np
    from rapidocr_onnxruntime import RapidOCR
    cv2.setNumThreads(2)
    engine = RapidOCR()
while size := sys.stdin.buffer.read(4):
    payload = sys.stdin.buffer.read(struct.unpack("<I", size)[0])
    try:
        frame = cv2.imdecode(np.frombuffer(payload, np.uint8), cv2.IMREAD_COLOR)
        rows = []
        for top in range(0, len(frame), 1400):
            part = frame[max(0, top-60):top+1460]
            with contextlib.redirect_stdout(sys.stderr):
                lines, _ = engine(part)
            for polygon, text, score in lines or []:
                xx, yy = zip(*polygon)
                y = min(yy) + max(0, top-60)
                h = max(yy)-min(yy)
                if top <= y+h/2 < top+1400:
                    rows.append(dict(x=int(min(xx)), y=int(y), w=int(max(xx)-min(xx)), h=int(h), text=text))
        print(json.dumps(rows), flush=True)
    except Exception:
        print("null", flush=True)
