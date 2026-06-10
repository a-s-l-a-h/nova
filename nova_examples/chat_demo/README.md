
# NovaBus Chat Example 

This example demonstrates a two-way chat application using NovaBus. Two clients (`alice` and `bob`) will communicate across two isolated data zones (`chat_commands` and `chat_telemetry`) managed by the Nova Supervisor.

## 🛠️ 1. Setup & Prerequisites

By default, this example folder only contains the `chat.py` file. Before running the example, you need to copy the core NovaBus files from your main project directory into this folder.

**Copy the following files into this directory:**
1. `libnova_bus_c_api.so` (The core C shared library)
2. `nova_bus_manager` (The background manager binary)
3. **Supervisor File (Choose one based on your preference):**
   * `nova_supervisor_linux` (Standalone executable)
   * `supervisor_py.py` / `supervisor_gui.py` (Python Streamlit version)

*(Note: Ensure your binaries are executable. You can run `chmod +x nova_bus_manager nova_supervisor_linux` in your terminal).*

---

## 📂 Expected Directory Structure

Before running the project, your directory must look like this. By default, this example folder only contains `chat.py`. You will need to copy the missing files into this folder (see Step 2).

```text
.
├── chat.py
├── libnova_bus_c_api.so
├── note.txt
├── nova_bus_manager
├── nova_data
├── nova_supervisor_linux
├── nova_tools
│   └── code-server
└── supervisor_py.py
```

## 🚀 2. Start the Supervisor GUI

You have two options for running the Supervisor GUI. You only need to choose **one**.

### Option A: Standalone Executable (No Python needed)
Run the compiled Linux binary directly:
```bash
./nova_supervisor_linux
```
This will start the supervisor and open a web GUI at **http://localhost:4000**.

### Option B: Python Version
If you prefer running the Python Streamlit version, run:
```bash
streamlit run supervisor_py.py
```
*(Streamlit will automatically open the GUI in your default web browser).*

---

## ⚙️ 3. Configure the Supervisor

Once the GUI is open in your browser, configure the network exactly as follows:

1. **Set Project Name:**
   * Enter the project name as: `test`
2. **Create Zones:**
   * Create a zone named: `chat_commands`
   * Create a zone named: `chat_telemetry`
3. **Assign Permissions:**
   * Navigate to the **Process/Permissions** window.
   * Apply the following permissions for the two users:

```json
"permissions": {
    "alice": {
      "chat_commands": "read_write",
      "chat_telemetry": "read_only"
    },
    "bob": {
      "chat_commands": "read_only",
      "chat_telemetry": "read_write"
    }
}
```

---

## 💬 4. Run the Chat Clients

Now that the supervisor is running and configured, open **two separate terminal windows** (ensure you are inside the `chat_demo` directory in both).

### Terminal 1 (Alice)
Set the project name environment variable, then start Alice's chat client:
```bash
export NOVA_BUS_PROJECT_NAME=test
python3 chat.py alice
```

### Terminal 2 (Bob)
Set the project name environment variable, then start Bob's chat client:
```bash
export NOVA_BUS_PROJECT_NAME=test
python3 chat.py bob
```

---

## 🎉 How it Works

* **Alice** writes to `chat_commands` and reads from `chat_telemetry`.
* **Bob** writes to `chat_telemetry` and reads from `chat_commands`.
* When Alice types a message, it travels through her write zone, and Bob receives it via his read zone.






