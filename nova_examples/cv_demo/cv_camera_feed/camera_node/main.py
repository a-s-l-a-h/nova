import cv2
import sys
import os

# Add parent directory to path so we can import nova_api
sys.path.append(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import nova_api

def main():
    print("[Camera] Starting up...")
    nova_api.connect("camera_node")
    
    # 2MB maximum payload size
    wh = nova_api.open_write("camera_frames", 2 * 1024 * 1024)
    if wh < 0:
        print("[Camera] No permission to write to 'camera_frames'. Waiting for Supervisor...")
    
    cap = cv2.VideoCapture(1)
    if not cap.isOpened():
        print("[Camera] Error: Cannot open webcam")
        sys.exit(1)

    print("[Camera] Streaming. Press 'q' in terminal or UI to quit.")
    
    try:
        while True:
            ret, frame = cap.read()
            if not ret: continue
            
            # Encode frame to JPEG. Quality 85 is a good balance of speed/size.
            # This makes the payload ~50-100kb instead of 1MB+ raw bytes.
            encoded, buffer = cv2.imencode('.jpg', frame, [cv2.IMWRITE_JPEG_QUALITY, 85])
            if encoded and wh >= 0:
                # Write bytes to shared memory
                nova_api.write(wh, buffer.tobytes())
            
            # Re-try opening handle if it failed earlier
            if wh < 0:
                wh = nova_api.open_write("camera_frames", 2 * 1024 * 1024)

    except KeyboardInterrupt:
        pass
    finally:
        cap.release()
        nova_api.disconnect()

if __name__ == "__main__":
    main()