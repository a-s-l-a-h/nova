import cv2
import sys
import os
import numpy as np

sys.path.append(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import nova_api

def main():
    nova_api.connect("display_node")
    rh = nova_api.open_read("camera_frames", 0) # 0 = EventDriven (Instant wake up)
    
    print("[Display] Waiting for frames...")
    try:
        while True:
            if rh < 0:
                rh = nova_api.open_read("camera_frames", 0)
                cv2.waitKey(1000)
                continue

            # Block until a frame arrives (max 1000ms wait)
            data = nova_api.read(rh, 1000)
            if data:
                np_arr = np.frombuffer(data, np.uint8)
                frame = cv2.imdecode(np_arr, cv2.IMREAD_COLOR)
                
                cv2.imshow('Raw Feed', frame)
                
            if cv2.waitKey(1) & 0xFF == ord('q'):
                break
    finally:
        cv2.destroyAllWindows()
        nova_api.disconnect()

if __name__ == "__main__":
    main()