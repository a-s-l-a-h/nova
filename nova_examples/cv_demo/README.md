
# NovaBus Computer Vision Example (`cv_demo`)

This example demonstrates how to use NovaBus for high-performance, inter-process computer vision pipelines. A main **camera node** captures video and publishes frames to a shared memory zone. Multiple independent **worker nodes** (edge detection, grayscale, cartoon filter, etc.) read these frames simultaneously and process them in real time.

## 📂 1. Directory Structure

Your project folder should look like this:

```text
cv_demo
├── cv_camera_feed
│   ├── camera_node
│   │   └── main.py
│   ├── cartoon_node
│   │   └── main.py
│   ├── display_node
│   │   └── main.py
│   ├── edge_node
│   │   └── main.py
│   ├── gray_node
│   │   └── main.py
│   ├── heat_node
│   │   └── main.py
│   ├── motion_node
│   │   └── main.py
│   ├── orb_node
│   │   └── main.py
│   └── nova_api.py
└── nova
    ├── libnova_bus_c_api.so
    ├── nova_bus_manager
    ├── nova_supervisor_linux
    └── nova_tools
         └── code-server
    
```

---

## 🛠️ 2. Environment Setup

Before running the nodes, you need to set up a Python virtual environment and install OpenCV. Open your terminal in the `cv_demo` directory and run:

```bash
# 1. Create a virtual environment
python3 -m venv venv

# 2. Activate the virtual environment
source venv/bin/activate

# 3. Install required libraries
pip install opencv-python numpy
```

---

## 🚀 3. Start the Supervisor

You must run the supervisor from **inside** the `nova` folder so it can locate the manager binary properly.

```bash
# Navigate to the nova directory
cd nova

# Launch the standalone Linux supervisor
./nova_supervisor_linux
```
Once running, open your web browser and go to **http://localhost:4000**.

---

## ⚙️ 4. Supervisor GUI Configuration

Configure the supervisor network via the web interface by following these exact steps:

### A. Initialize the Project
*   **New Project Name:** Create a new project and name it **`cv_camera_feed`** (do this first!).

### B. Configure Settings
*   Navigate to the **Settings** tab.
*   **Manager Binary Path:** Ensure this is set to `./nova_bus_manager`.
*   **Auto-start on boot:** Toggle this **ON**. (This ensures that next time you start the supervisor, all your camera and vision nodes will launch automatically).
*   Click **Save Settings**.

### C. Create the Data Zone
*   Navigate to the **Zones** tab.
*   Create a single new zone named: `camera_frames`

### D. Assign Permissions
*   Scroll down to the **Permissions** section and apply the following permissions:
    *   `camera_node` ➔ **read_write**
    *   `cartoon_node` ➔ **read_only**
    *   `display_node` ➔ **read_only**
    *   `edge_node` ➔ **read_only**
    *   `gray_node` ➔ **read_only**
    *   `heat_node` ➔ **read_only**
    *   `motion_node` ➔ **read_only**
    *   `orb_node` ➔ **read_only**

### E. Add the Processes
*   Navigate to the **Processes** tab. Add your nodes here in order (e.g., `camera_node` first, then `display_node`, `edge_node`, etc.).
*   For **each** process, set the **Environment Variable**: 
    ```bash
    export NOVA_BUS_PROJECT_NAME=cv_camera_feed
    ```
*   For **each** process, provide the execution command. *Note: Replace `/path/to/your/cv_demo/` with your actual absolute file path!*
    
    **Example Command for `camera_node`:**
    ```bash
    source /path/to/your/cv_demo/venv/bin/activate && cd /path/to/your/cv_demo/cv_camera_feed/camera_node/ && python3 main.py
    ```
    **Example Command for `edge_node`:**
    ```bash
    source /path/to/your/cv_demo/venv/bin/activate && cd /path/to/your/cv_demo/cv_camera_feed/edge_node/ && python3 main.py
    ```

---

##  5. Run the Demo

Once everything is configured in the GUI:
1. Go to the **Processes** tab.
2. Click **Run** on the `camera_node` (your webcam light should turn on).
3. Click **Run** on `edge_node`, `display_node`, or any other node you want to test. Windows will pop up showing the live OpenCV feeds!

*(Since you enabled "Auto-start on boot" in the Settings, the next time you run `./nova_supervisor_linux`, all these configured nodes will start up on their own!)*

---

## 🧠 Under the Hood

To make things easy, all nodes import `nova_api.py`, which is a lightweight Python wrapper around the `libnova_bus_c_api.so` library.

**How the Camera Node Writes Data:**
The `camera_node` connects to the bus, requests a 2MB payload write zone, compresses the frame to a `.jpg` buffer for maximum speed, and writes it to the bus.
```python
# camera_node/main.py
encoded, buffer = cv2.imencode('.jpg', frame, [cv2.IMWRITE_JPEG_QUALITY, 85])
nova_api.write(wh, buffer.tobytes())
```

**How the Worker Nodes Read Data:**
The `edge_node` (and others) connect to the bus, open the zone as read-only, decode the incoming bytes back into an OpenCV image, and apply their specific math/filters.
```python
# edge_node/main.py
data = nova_api.read(rh, 1000)
if data:
    np_arr = np.frombuffer(data, np.uint8)
    frame = cv2.imdecode(np_arr, cv2.IMREAD_COLOR)
    edges = cv2.Canny(frame, 100, 200) # Apply Edge Filter
    cv2.imshow('Edge Feed', edges)
```