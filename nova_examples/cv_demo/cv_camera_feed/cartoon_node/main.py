import cv2, sys, os, numpy as np
sys.path.append(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import nova_api

def main():
    nova_api.connect("cartoon_node")
    rh = nova_api.open_read("camera_frames", 0)
    
    print("[Cartoon Node] Waiting for frames...")
    try:
        while True:
            if rh < 0:
                rh = nova_api.open_read("camera_frames", 0)
                cv2.waitKey(1000)
                continue

            data = nova_api.read(rh, 1000)
            if data:
                frame = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
                
                # PROCESS: Cartoon Effect
                # 1. Get edges
                gray = cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY)
                gray = cv2.medianBlur(gray, 5)
                edges = cv2.adaptiveThreshold(gray, 255, cv2.ADAPTIVE_THRESH_MEAN_C, cv2.THRESH_BINARY, 9, 9)
                
                # 2. Smooth colors
                color = cv2.bilateralFilter(frame, 9, 300, 300)
                
                # 3. Combine
                cartoon = cv2.bitwise_and(color, color, mask=edges)
                
                cv2.imshow('Cartoon Effect', cartoon)
                
            if cv2.waitKey(1) & 0xFF == ord('q'): break
    finally:
        cv2.destroyAllWindows()
        nova_api.disconnect()

if __name__ == "__main__":
    main()