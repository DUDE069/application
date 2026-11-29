# DUDE Windows Utilities 🚀

[![Deploy Software Hub](https://github.com/DUDE069/application/actions/workflows/deploy-hub.yml/badge.svg)](https://github.com/DUDE069/application/actions/workflows/deploy-hub.yml)
[![Windows 10/11 Compatible](https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011%20(64--bit)-0078D4?logo=windows)](https://dude069.github.io/application/)
[![Zero Dev Tools Required](https://img.shields.io/badge/Dependencies-Zero%20Dev%20Tools-28A745)](https://dude069.github.io/application/)

An automated Windows software distribution ecosystem and storefront for personal utilities. Friends and users can install, run, and update utilities without needing VS Code, Python, Node.js, terminals, or any development environments.

🌐 **Live Web Storefront:** [https://dude069.github.io/application/](https://dude069.github.io/application/)

---

## ⚡ 1-Click PowerShell Universal Install

Anyone can install the complete utility suite directly from their Windows PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/DUDE069/application/main/install.ps1 | iex"
```

### What happens when run:
1. Downloads and validates the published application catalog.
2. Installs utilities into user space (`%LocalAppData%\Programs\DUDE-Utilities`) with **zero administrator prompts**.
3. Creates a **DUDE Applications** folder directly on the **Desktop** containing one-click shortcuts to each utility plus an application launcher.
4. Adds shortcuts to the Windows **Start Menu**.

---

## 📦 Included Applications

| Application | Technology | Category | Description |
| :--- | :--- | :--- | :--- |
| **Activity Notch** | Tauri v2 + Rust + React | System Utility | Interactive Dynamic Island notch with live system telemetry, volume scrubber, and media controls. |
| **Quick Notes** | Tauri v2 + Rust + SQLite | Productivity | Ultra-fast offline note-taking workspace with instant SQLite FTS5 search and zero-hide UI. |
| **Keyboard Sound Studio** | Native Rust + WASAPI | Audio & Customization | Low-latency mechanical switch acoustics for any Windows keyboard. |

*Experimental or private utilities are safely isolated and excluded via `distribution/apps.json`.*

---

## 🛠️ Repository Architecture

```
application/
├── .github/
│   └── workflows/
│       ├── deploy-hub.yml            # Deploys web storefront to GitHub Pages
│       └── build-and-release.yml     # Automated build & release workflow
├── distribution/
│   ├── apps.json                     # Master catalog: versioning & publishing flags
│   ├── apps.schema.json              # Schema validation for apps.json
│   ├── install.ps1                   # One-line universal installer
│   └── scripts/
│       ├── Manage-Startup.ps1        # Non-admin Windows startup manager
│       └── package-inno.iss          # Inno Setup Windows installer specification
├── website/                          # Windows 11-inspired GitHub Pages storefront
│   ├── index.html                    # Storefront UI
│   ├── style.css                     # Fluent Design styles
│   ├── script.js                     # Dynamic catalog loader
│   ├── apps.json                     # Synchronized catalog for web
│   └── assets/icons/                 # Modern SVG application icons
├── docs/
│   └── OWNER_GUIDE.md                # Complete developer guide for adding apps & updates
├── install.ps1                       # Root installer entrypoint
└── README.md                         # Main repository landing page
```

---

## 📖 Management & Operations

* **Want to add a new app in the future?**
* **Want to toggle an app between public and private?**
* **Want to publish a bug fix or update?**

See the complete guide in [docs/OWNER_GUIDE.md](docs/OWNER_GUIDE.md).

---

## 🛡️ Security & Privacy
* **Zero Administrator Privileges Required:** All applications install to user-space directories.
* **Clean Uninstallation:** Running the provided uninstaller completely cleans up all shortcuts, registry keys, and program files.
* **Windows SmartScreen Transparent:** Unsigned open-source binaries trigger the standard Windows *"Unknown Publisher"* warning. Instructions on how to click *"More info" &rarr; "Run anyway"* are provided on the website.
