# User guide

## Install or run portable

Download the Windows x64 installer from [Releases](https://github.com/Enan511/Ultimate-File-Shipper/releases). Run setup, choose an installation folder, and launch Ultimate File Shipper. The installer includes the tunnel helper and WebView2 loader; Windows needs the Microsoft Edge WebView2 runtime. The current release is unsigned.

For portable use, extract the complete portable ZIP into a writable folder. Launch `ultimate-file-shipper.exe`. Keep `cloudflared.exe`, `WebView2Loader.dll`, and the notices alongside it. Moving the executable by itself can prevent launch or internet sharing. A shortcut can point to this executable with its containing folder as the working directory.

## Share on the same Wi-Fi

1. Click **Add files**, use **Choose files / Choose folders**, paste absolute paths, or drag items into the window. `Ctrl+K` opens Quick Add.
2. Open **Connection options**. Choose **Local** and leave the network adapter on automatic, or select the adapter your receiver can reach.
3. Click **Start server**. The preferred port is 8080; if occupied, the actual available port appears in the dashboard.
4. Click **Share this session**. Send the standard link and session PIN separately, or let the receiver scan the QR code and enter the PIN.
5. The receiver opens the link in a browser. No receiver installation or account is needed.

Both devices must be able to reach each other. Guest networks and access-point client isolation can block this even when both devices show the same Wi-Fi name. Allow UFS on your private network if Windows Firewall asks. Stop the server before switching adapters or ports.

## Share over the internet

Stop any running session, open **Connection options**, choose **Global**, and start the server. UFS starts its bundled Cloudflare helper and waits for an established tunnel connection before advertising an HTTPS link. A new hostname can take about a minute to resolve. Keep the app and tunnel running while sharing; the URL expires when the tunnel stops.

Quick Tunnels have no uptime guarantee and use a different hostname each session. LAN HTTP and global HTTPS have different privacy boundaries; see [Security](../SECURITY.md).

## Links and PINs

- **Copy standard link** and the default QR require manual PIN entry.
- **Copy link with PIN** stores the credential in the URL fragment, such as `#pin=4821`. Anyone with this link can attempt to unlock the session. Use private messaging for trusted recipients.
- **Include PIN in the QR code** is optional and off initially.
- Leave the PIN field in Settings empty to generate a new six-digit PIN per session, or configure a 4–6 digit PIN / 8–128 character password. Credentials are not saved to the preferences file.

Receiver authentication lasts 30 minutes and is extended while that device is watching a movie or downloading. A new request after expiry requires unlocking again. Stopping the server revokes its authenticated receiver sessions.

## Movie library

Click **Add movie folders** on the dashboard, or open **Movies** and click **Choose movie folders**. There is no need to add movies one by one. UFS finds the videos inside, including subfolders, and lists only those; other files in the folders are not shared. Folder locations are remembered after a restart. Removing a folder stops sharing it and never touches the files. A folder with videos that was shared through **Add files** appears here too, until you remove that share or restart UFS; **Remember folder** keeps it. A folder on an unplugged drive stays listed as **Folder not found** and returns when the drive does. While someone has the page open, new files appear within about half a minute; **Refresh** looks immediately.

On the receiving device, the **Movies** tab shows your folders. Tap one to open it, and use the path above the list or the browser's back button to go up. Search and sort look through every folder below the current one. Each movie offers **Stream** and **Download**. Streaming sends the original file without conversion, so the browser must support its format. If there is no picture or no sound, choose **Play in app**.

**Play in app** shows a link for that movie. **Copy link** lets you paste it into any player that opens network links, such as VLC’s Open Network Stream. You can also open it directly: Android uses your default video player or asks which one to use, iPhone and iPad offer VLC and Infuse because iOS has no default video player, and computers download a small playlist file that opens in their default player. The link needs no PIN, so share it only with people you trust. It works for up to 12 hours and stops when you stop the server or the receiver locks its session.

## Files and downloads

Files stay at their original paths. Removing a share removes access and cancels its active transfers; it does not delete the original.

On a phone, tap **Download** or swipe a file to the right. Individual files support HTTP resume. Folders and **Download all** are ZIP64 streams assembled during the download, without a temporary archive. ZIP length is unknown until finished and ZIP downloads cannot resume. Media previews use browser image/audio/video players; SVG and non-media documents are not previewed inline.

On supported secure browsers, the receiver can choose a destination and stream directly to disk. Other browsers use their normal Downloads manager. The page reports bytes sent by the host; the browser reports saving status. **Keep screen awake** needs a supporting browser and HTTPS or another secure context, so it is disabled on ordinary LAN HTTP.

## Delete after a saved download

Deletion is off by default. In Shared Files, click **Keep original** for an item, review its original path, and type `DELETE` to arm deletion. This is irreversible after a qualifying saved-file receipt.

Previews, incomplete transfers, and repeated partial ranges do not trigger deletion. A supporting direct-to-disk browser sends its receipt after saving closes. Other receivers must verify the complete file in Downloads and select **I saved this download**. Changed source files are preserved by metadata checks; newly added folder contents are not recursively removed. Do not edit or replace armed sources while sharing.

## Preferences and tray

Settings include session expiry (15/30/60 minutes or never), auto-stop after a complete delivery, aggregate bandwidth per client, notifications, sound, close-to-tray, and opt-in clipboard path watching. Network, PIN, and expiry changes require stopping the session. Click **Save settings** to apply edits.

Closing normally hides the window in the tray. The tray menu offers Show Dashboard, Stop Server, and Quit. Closing the dashboard is different from stopping the server. Clipboard watching recognizes copied absolute text paths while hidden/minimized and offers an explicit Add action; it does not silently share clipboard content.

## Troubleshooting

| Problem                           | Action                                                                                                        |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| App does not launch               | Extract the entire portable package; confirm WebView2 is installed. Use the installer when unsure.            |
| Receiver cannot reach a local URL | Confirm adapter, actual port, private firewall access, and absence of client isolation/VPN routing conflicts. |
| Internet hostname is not found    | Wait for DNS propagation, then retry. Restart the session if the tunnel disconnected.                         |
| PIN requests are limited          | Wait at least one minute after too many failed attempts.                                                      |
| Source changed/unavailable        | Remove and re-add it after changes finish. Check permissions and keep the source available.                   |
| QR code no longer works           | Restarted or expired sessions need the current sharing link and credential.                                   |
| A movie has no picture or sound   | The browser does not support its format. Use **Play in app**, or download it and play it in another app.      |
| ZIP progress lacks a percentage   | Streamed ZIP size is unknown. Sent bytes are available, but a reliable final percentage is not.               |
| No notification sound             | Enable Delivery chime and interact with the dashboard, such as starting the server, to enable audio.          |

Shared files, peers, transfer history, and total-byte telemetry are in memory for the current app run. Preferences and movie folder locations persist in the app configuration directory.
