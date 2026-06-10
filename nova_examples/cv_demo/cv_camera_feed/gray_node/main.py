import cv2, sys, os, numpy as np
sys.path.append(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import nova_api

def main():
    nova_api.connect("gray_node")
    rh = nova_api.open_read("camera_frames", 0)
    
    print("[Grayscale] Waiting for frames...")
    try:
        while True:
            if rh < 0:
                rh = nova_api.open_read("camera_frames", 0)
                cv2.waitKey(1000)
                continue

            data = nova_api.read(rh, 1000)
            if data:
                np_arr = np.frombuffer(data, np.uint8)
                frame = cv2.imdecode(np_arr, cv2.IMREAD_COLOR)
                
                # PROCESS: Convert to grayscale
                gray = cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY)
                cv2.imshow('Grayscale Feed', gray)
                
            if cv2.waitKey(1) & 0xFF == ord('q'):
                break
    finally:
        cv2.destroyAllWindows()
        nova_api.disconnect()

if __name__ == "__main__":
    main()