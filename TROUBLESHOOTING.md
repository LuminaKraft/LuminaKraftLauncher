# LKLauncher - Troubleshooting Guide

> **Note:** The launcher now automatically detects these errors and shows solutions directly in the app.

## The Game Crashed

**Error patterns:** `^game_crashed$`

**Solution:**

Minecraft closed unexpectedly. This is usually caused by not enough RAM, an outdated graphics driver, or a mod conflict.

1. Try again: sometimes it is a one-off
2. Check the RAM assigned to the modpack in its settings
3. Update your graphics drivers
4. If it keeps happening, open the instance folder and send the latest file in 'crash-reports' to support

---

## Update Required

**Error patterns:** `modpack_outdated`

**Solution:**

A new version of this modpack has been published. You need to update it before playing so your mods match the server.

Close this window and press 'Update'.

---

## Update Not Finished

**Error patterns:** `update_incomplete`

**Solution:**

The last update of this modpack was cancelled or failed half way, so it has mods from two versions. It won't start like that.

Open the modpack options and press 'Reinstall modpack' ('Repair' only fixes Minecraft, not the mods). Your worlds are kept.

---

## Microsoft Unavailable

**Error patterns:** `microsoft_auth_unavailable`

**Solution:**

Microsoft could not be reached to renew your session, so the game was not started. Your account stays signed in.

Check your internet connection and press Play again in a few minutes, or switch to offline mode.

---

## Microsoft Session Expired

**Error patterns:** `microsoft_session_expired`

**Solution:**

Your Microsoft session could not be renewed, so the game was not started (you would be kicked from the server).

1. Go to Settings and sign out of your Microsoft account
2. Sign in again with Microsoft
3. Press Play again

If it keeps happening, check your internet connection.

---

## Cannot Reach CurseForge

**Error patterns:** `curseforge api`

**Solution:**

The mod list could not be downloaded from CurseForge, so nothing was installed or changed.

1. Check your internet connection
2. Wait a minute and click 'Retry'
3. If it keeps failing, CurseForge may be down: try again later

---

## Corrupted Download

**Error patterns:** `could not find eocd`, `invalid zip archive`, `zip.*corrupt`

**Solution:**

The downloaded file is corrupted or incomplete.

1. Click 'Retry' to download again
2. Make sure you have a stable internet connection
3. If the problem persists, delete the modpack and try again

---

## File In Use

**Error patterns:** `os error 32`, `being used by another process`, `utilizado por otro proceso`

**Solution:**

A file is being used by another process.

1. Close Minecraft if it's running
2. Close any file explorer windows showing the modpack folder
3. Wait a few seconds and try again
4. If it persists, restart your computer

---

## Connection Error

**Error patterns:** `error decoding response`, `failed to read chunk`

**Solution:**

There was a network error during download.

1. Click 'Retry' to try again
2. Check your internet connection
3. If using Wi-Fi, try moving closer to the router
4. If the problem persists, try again later

---

## Cannot Connect to Mojang

**Error patterns:** `piston-meta.mojang.com`, `error sending request.*mojang`, `launchermeta.mojang.com`

**Solution:**

Could not connect to Mojang servers.

1. Check your internet connection
2. If using a VPN, try disabling it
3. Check if your antivirus is blocking the launcher
4. Try again in a few minutes (servers might be down)

---

## Antivirus Blocking Files

**Error patterns:** `NoClassDefFoundError.*GsonBuilder`, `com/google/gson/GsonBuilder`

**Solution:**

Your antivirus may be blocking or deleting required files.

1. Add an exclusion for %APPDATA%\LKLauncher in your antivirus
2. Delete the folder %APPDATA%\LKLauncher\meta\libraries
3. Reinstall the modpack

This forces re-download of all required libraries.

---

## Forge Installation Failed

**Error patterns:** `FileNotFoundException.*forge-installer-extracts`, `forge-installer.*not found`

**Solution:**

Forge installation files are corrupted or missing.

1. Add an exclusion for %APPDATA%\LKLauncher in your antivirus
2. Uninstall this launcher completely
3. Delete the folder %APPDATA%\LKLauncher
4. Reinstall the launcher and try again

---

## Java Error

**Error patterns:** `java virtual machine launcher`, `a java exception has occurred`

**Solution:**

A Java error occurred, usually due to insufficient memory or antivirus interference.

1. Close programs that use a lot of memory
2. Check that your antivirus isn't blocking Java
3. Try lowering the RAM allocation in Settings
4. If it persists, delete the modpack and reinstall

---

## Download Verification Failed

**Error patterns:** `sha256.*no coincide`, `sha256.*mismatch`, `descarga corrupta`, `download corrupt`

**Solution:**

The downloaded file doesn't match the expected hash.

1. Click 'Retry' to download again
2. Make sure you have a stable internet connection
3. If the problem persists, your connection may be unstable

---

## Not Enough Memory

**Error patterns:** `^crash_cause:out_of_memory$`

**Solution:**

Minecraft ran out of RAM.

1. Close the browser and other heavy programs
2. In the modpack options, raise the RAM (or use the recommended value)
3. If your PC has 8 GB or less, give Minecraft 4-5 GB, not more

---

## Wrong Java Version

**Error patterns:** `^crash_cause:wrong_java$`

**Solution:**

A mod needs a newer Java than the one being used.

1. In the modpack options, remove any custom Java path so the launcher uses its own
2. Press Repair and try again

---

## Duplicate Mods

**Error patterns:** `^crash_cause:duplicate_mods$`

**Solution:**

The same mod is installed twice (usually an extra copy added by hand).

1. Open the instance folder → mods
2. Delete the extra copy you added, or press Repair

---

## A Mod Is Missing

**Error patterns:** `^crash_cause:missing_dependency$`

**Solution:**

A mod needs another mod (or a different Forge version) that is not installed.

1. Press Repair so the modpack files are checked again
2. If you added mods by hand, remove them
3. If it keeps happening, report it on Discord: the modpack may need an update

---

## Mod Conflict

**Error patterns:** `^crash_cause:mod_conflict$`

**Solution:**

Two mods are not compatible with each other.

1. If you added mods by hand, remove them and try again
2. Otherwise press Repair
3. If it keeps happening, report it on Discord with the crash report

---

## Graphics Driver Problem

**Error patterns:** `^crash_cause:graphics_driver$`

**Solution:**

Your graphics card driver could not start Minecraft.

1. Update your graphics driver (NVIDIA, AMD or Intel website)
2. On laptops, make the launcher use the dedicated GPU
3. Restart the PC and try again

---

## Damaged Mod File

**Error patterns:** `^crash_cause:corrupt_file$`

**Solution:**

A mod file is damaged (an interrupted download or the antivirus).

1. Press Repair
2. If your antivirus quarantined files, restore them and add an exception for the launcher folder

---

## Not Enough Disk Space

**Error patterns:** `^preflight:disk_space$`

**Solution:**

There is not enough free space to install the modpack ({{detail}}).

1. Free up space (Downloads folder, Recycle Bin, old games)
2. Or move the launcher folder to another disk in Settings → Launcher folder

---

## Java Was Removed

**Error patterns:** `^preflight:java_damaged$`

**Solution:**

The Java that the launcher downloaded is incomplete: an antivirus probably quarantined it.

1. Restore java.exe from your antivirus quarantine, or add an exception for the launcher folder
2. Then press Retry: the launcher will download what is missing

---

## Secure Connection Rejected

**Error patterns:** `TLS_CERTIFICATE_ERROR`, `^preflight:network_certificate$`

**Solution:**

The security certificate of a download server was not accepted, so nothing was downloaded.

1. Check that the date and time of your computer are correct
2. Disable HTTPS scanning in your antivirus, or try another network
3. Click Retry

---

## Server Address Not Found

**Error patterns:** `^preflight:network_dns$`

**Solution:**

The launcher could not find the address of: {{detail}}.

1. Check your internet connection
2. If you use a VPN, proxy or custom DNS, try without it
3. Click Retry

---

## Connection Refused

**Error patterns:** `^preflight:network_refused$`

**Solution:**

The connection to {{detail}} was refused.

1. If you use a proxy, check that it is running
2. Check your firewall or antivirus
3. Click Retry

---

## Server Not Responding

**Error patterns:** `^preflight:network_timeout$`

**Solution:**

{{detail}} did not answer in time.

1. Check your internet connection
2. Wait a few minutes: the server may be busy
3. Click Retry

---

## Could Not Connect

**Error patterns:** `^preflight:network_blocked$`

**Solution:**

The launcher could not connect to: {{detail}}.

1. Check your internet connection
2. Check your proxy, firewall or antivirus, or try another network
3. Click Retry

---

## How to get logs

### Minecraft logs
Location: `%APPDATA%\LKLauncher\instances\<modpack-id>\logs\latest.log`

From the launcher: In "My Modpacks", click the folder button (Open Instance) next to the settings icon. This opens the file explorer in the modpack folder. Inside, go to the `logs` folder and open `latest.log`.
