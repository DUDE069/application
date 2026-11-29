# DUDE Windows Utilities - Owner & Developer Operations Guide

This guide covers everything you need to know to manage, update, and expand your Windows software distribution system.

---

## 1. How the Architecture Works

Your distribution system has three primary interfaces:
1. **The Web Store (`website/`)**: Hosted on GitHub Pages (`https://dude069.github.io/application/`). Shows cards for all published utilities with download buttons, changelogs, and SmartScreen tips.
2. **The 1-Click Terminal Installer (`install.ps1`)**: Friends run a single PowerShell command (`irm https://raw.githubusercontent.com/DUDE069/application/main/install.ps1 | iex`). It downloads, installs, and places a **DUDE Applications** folder directly on their Desktop with all utilities ready to launch.
3. **Master Configuration (`distribution/apps.json`)**: The single source of truth. Controls version numbers, download links, and publishing status.

---

## 2. How to Add a New Application in the Future

When you build a new Windows utility (e.g., `AwesomeTool`):

1. **Open `distribution/apps.json`**:
   Add a new entry inside the `"apps"` array:
   ```json
   {
     "id": "awesome-tool",
     "name": "Awesome Tool",
     "tagline": "Brief one-line summary of what it does.",
     "version": "1.0.0",
     "published": true,
     "category": "System Utility",
     "executable": "AwesomeTool.exe",
     "supports_startup": true,
     "startup_key": "DudeAwesomeTool",
     "size": "8.5 MB",
     "min_os": "Windows 10 / 11 (64-bit)",
     "download_url": "https://github.com/DUDE069/application/releases/download/v1.0.0-awesome-tool/AwesomeTool-v1.0.0.zip",
     "installer_url": "https://github.com/DUDE069/application/releases/download/v1.0.0-awesome-tool/AwesomeTool-Setup.exe",
     "icon": "assets/icons/tool.svg",
     "description": "Full description of your new utility.",
     "features": [
       "Feature one description",
       "Feature two description"
     ],
     "changelog": [
       {
         "version": "1.0.0",
         "date": "2026-11-29",
         "notes": "Initial release."
       }
     ]
   }
   ```
2. **Push your changes to GitHub**:
   GitHub Actions will automatically update your GitHub Pages store and the installer!

---

## 3. How to Enable or Disable Public Distribution

You have complete control over what is public vs. private:
* To **hide** an experimental, incomplete, or private utility from your website and the installer:
  Set `"published": false` in `distribution/apps.json`.
* To **publish** it when it is ready:
  Set `"published": true` in `distribution/apps.json`.

**You never need to touch the website HTML code to show or hide an application.**

---

## 4. How to Fix a Bug and Release an Updated Version

When you make a bug fix to an existing application:

1. **Update the Version in `distribution/apps.json`**:
   Increment `"version"` (e.g., from `"1.0.0"` to `"1.0.1"`).
   Update `"download_url"` and `"installer_url"` to point to the new release tag.
   Add a new entry to the `"changelog"` array.
2. **Create the GitHub Release**:
   * Go to your GitHub repository `DUDE069/application` &rarr; **Releases** &rarr; **Draft a new release**.
   * Tag: `v1.0.1-activity-notch` (or use the GitHub Actions `build-and-release` workflow).
   * Title: `Activity Notch v1.0.1`.
   * Drag and drop the compiled `.exe` or `.zip`.
   * Click **Publish Release**.
3. **How Friends Receive the Update**:
   * Friends can open the **DUDE Applications** folder on their Desktop and click **Check for Updates.bat**.
   * Or run `irm https://raw.githubusercontent.com/DUDE069/application/main/install.ps1 | iex` at any time to upgrade in place without losing their settings.

---

## 5. How You (Owner) Can Test and Use Everything Locally

You can test and use the system on your development machine right now:

1. **Run the Installer Locally**:
   Open PowerShell in this repository and run:
   ```powershell
   .\install.ps1
   ```
   The installer detects your existing compiled binaries on `D:\` (`D:\dynamic island`, `D:\INSANE-NOTES`, `D:\KEY-SOUNDEFFECT`) and creates the **DUDE Applications** folder on your Desktop with working shortcuts.

2. **Preview the Website Locally**:
   Run a simple local web server:
   ```powershell
   cd website
   python -m http.server 8080
   ```
   Open `http://localhost:8080` in your browser.

3. **Manage Windows Startup**:
   To test automatic sign-in startup:
   ```powershell
   # Check status:
   .\distribution\scripts\Manage-Startup.ps1 -AppId "quick-notes" -Action Status

   # Enable startup:
   .\distribution\scripts\Manage-Startup.ps1 -AppId "quick-notes" -Action Enable

   # Disable startup:
   .\distribution\scripts\Manage-Startup.ps1 -AppId "quick-notes" -Action Disable
   ```

---

## 6. How Users Uninstall Applications Cleanly

If a user or friend ever wants to uninstall:
* They can open the **Start Menu** &rarr; **DUDE Utilities** &rarr; click **Uninstall DUDE Utilities**.
* This automatically removes:
  * All program binaries in `%LocalAppData%\Programs\DUDE-Utilities`.
  * The Desktop `DUDE Applications` folder.
  * Start Menu shortcuts.
  * Automatic sign-in registry entries.
* Leaves zero background daemons or unwanted files.
