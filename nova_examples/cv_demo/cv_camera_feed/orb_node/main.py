import cv2, sys, os, numpy as np
sys.path.append(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import nova_api

def main():
    nova_api.connect("orb_node")
    rh = nova_api.open_read("camera_frames", 0)
    orb = cv2.ORB_create(nfeatures=500) # Limit to 500 points for clean view
    
    print("[ORB Node] Waiting for frames...")
    try:
        while True:
            if rh < 0:
                rh = nova_api.open_read("camera_frames", 0)
                cv2.waitKey(1000)
                continue

            data = nova_api.read(rh, 1000)
            if data:
                frame = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
                
                # Detect and draw keypoints
                keypoints, _ = orb.detectAndCompute(frame, None)
                orb_frame = cv2.drawKeypoints(frame, keypoints, None, color=(0, 255, 0), flags=0)
                
                cv2.imshow('ORB Features', orb_frame)
                
            if cv2.waitKey(1) & 0xFF == ord('q'): break
    finally:
        cv2.destroyAllWindows()
        nova_api.disconnect()

if __name__ == "__main__":
    main()