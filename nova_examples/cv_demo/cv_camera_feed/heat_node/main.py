import cv2, sys, os, numpy as np
sys.path.append(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import nova_api

def main():
    nova_api.connect("heat_node")
    rh = nova_api.open_read("camera_frames", 0)
    
    print("[Heat Node] Waiting for frames...")
    try:
        while True:
            if rh < 0:
                rh = nova_api.open_read("camera_frames", 0)
                cv2.waitKey(1000)
                continue

            data = nova_api.read(rh, 1000)
            if data:
                frame = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
                
                # Apply thermal-like heatmap
                heat = cv2.applyColorMap(frame, cv2.COLORMAP_JET)
                cv2.imshow('Thermal Heatmap', heat)
                
            if cv2.waitKey(1) & 0xFF == ord('q'): break
    finally:
        cv2.destroyAllWindows()
        nova_api.disconnect()

if __name__ == "__main__":
    main()