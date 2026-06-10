import cv2, sys, os, numpy as np
sys.path.append(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import nova_api

def main():
    nova_api.connect("motion_node")
    rh = nova_api.open_read("camera_frames", 0)
    
    prev_gray = None
    
    print("[Motion Node] Waiting for frames...")
    try:
        while True:
            if rh < 0:
                rh = nova_api.open_read("camera_frames", 0)
                cv2.waitKey(1000)
                continue

            data = nova_api.read(rh, 1000)
            if data:
                frame = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
                gray = cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY)
                gray = cv2.GaussianBlur(gray, (21, 21), 0)
                
                if prev_gray is None:
                    prev_gray = gray
                    continue
                
                # Compute absolute difference between current frame and previous frame
                frame_delta = cv2.absdiff(prev_gray, gray)
                _, thresh = cv2.threshold(frame_delta, 25, 255, cv2.THRESH_BINARY)
                
                cv2.imshow('Motion Detection', thresh)
                prev_gray = gray # Update previous frame
                
            if cv2.waitKey(1) & 0xFF == ord('q'): break
    finally:
        cv2.destroyAllWindows()
        nova_api.disconnect()

if __name__ == "__main__":
    main()