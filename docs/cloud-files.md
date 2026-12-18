# Open cloud files (Google Drive desktop/web and OneDrive desktop)

Doc4Me desktop can open supported document links pasted in **File › Open**, or browse supported
files in the root of a connected Google Drive or OneDrive account. The web app supports Google
Drive only. Desktop sign-in opens the system browser; the web app uses Google Identity Services in
the browser. Client IDs are public; client secrets and access tokens are never stored in preferences.

On desktop, the cloud link field accepts Google Drive file and Google Docs links, OneDrive share
links, and SharePoint-hosted OneDrive links. The web app accepts Google Drive file and Google Docs
links and lists up to 100 supported documents from the connected Google Drive root folder. Use a
share link for files in another folder or a shared folder.

For Google Drive, opening requests `drive.readonly` so the app can read files you select, including
existing files. Saving separately requests the broader `drive` permission.

## Save changes

On desktop, OneDrive `.docx` files save back to the same file. Google Drive represents Google Docs
as native documents; Doc4Me exports one to `.docx` for opening and editing, then Save converts it
back into that same native Google Doc. A legacy `.doc` can be opened and edited, but Save creates a
`.docx` copy in the same folder on either desktop provider and leaves the `.doc` original untouched.

Desktop checks the selected provider's file version and the web app checks Google Drive's version
before overwriting a cloud document. Web downloads and saves are limited to 128 MiB per file. Cloud
access requires **Allow Doc4Me to use online services** in the Trust Center.

## Configure OAuth for GitHub Pages

GitHub Pages is a static site and uses a public Google OAuth client ID; it does not need or accept a
client secret. Register the Google client as a **Web application**. Then run **Build Web App on
GitHub Pages** from `main` and fill in `google_client_id`. The workflow embeds this ID only in the
Pages artifact. To reuse it on later runs, add the repository Actions variable
`DOC4ME_WEB_GOOGLE_DRIVE_CLIENT_ID`; the workflow input overrides that variable. The ID is public
and appears in the built web app. Never enter a client secret.

- Google authorized JavaScript origin: `https://veevie55.github.io`

The Pages app starts with the configured Google ID, which takes precedence over an older Google ID
saved in that browser. Its Trust Center hides the Google client ID field; update the workflow input
or repository variable to change it. A separately built Web App does not receive these workflow
values and continues to use the Google client ID field in **File › Options › Trust Center**.

## Configure Google Drive for desktop

1. In [Google Cloud credentials](https://console.cloud.google.com/apis/credentials), enable the
   Google Drive API for a project and configure the OAuth consent screen.
2. Create an OAuth client with application type **Desktop app**. This must be a separate client
   from the **Web application** client used by the browser builds.
3. Copy the **Desktop app** client ID into **File › Options › Trust Center › Google Drive OAuth
   client ID**, or configure it as the `DOC4ME_DESKTOP_GOOGLE_DRIVE_CLIENT_ID` repository variable
   and select **repository-variable** in the Release workflow. A Release can also take the public ID
   directly as an input. Do not use the web client ID here: desktop sign-in sends a loopback redirect
   at `http://127.0.0.1:<temporary-port>`.
4. Keep **Allow Doc4Me to use online services** on when opening a cloud file.

Desktop requests `drive.readonly` to open files and the broader `drive` permission to save. It uses
PKCE with Google's desktop loopback redirect. Google's documentation marks the Desktop app client
secret optional, but some Google token endpoint responses require it. If the response says
`client_secret is missing`, add the Desktop app's generated client secret as the repository Actions
secret `DOC4ME_DESKTOP_GOOGLE_DRIVE_CLIENT_SECRET` before building. It is compiled into the desktop
binary and is public/extractable by design; do not use a Web application client secret. The secret
and OAuth tokens are never saved in preferences. The first connection may show an unverified-app
notice until the OAuth app is published or your account is added as a test user.

## Configure Google Drive for the web app

The static web app uses Google's Google Identity Services token flow; it has no backend. Create a
separate **Web application** OAuth client rather than reusing a desktop client.

1. Enable the Google Drive API and configure the OAuth consent screen in Google Cloud.
2. Create a **Web application** OAuth client.
3. Add the site's origin under **Authorized JavaScript origins**. For GitHub Pages, enter
   `https://veevie55.github.io` (origins do not include `/doc4me`). For another host, enter its
   HTTPS origin.
4. For the GitHub Pages app, pass the client ID as `google_client_id` when running the Pages
   workflow or set the repository variable described above. For a separately built Web App, copy
   it into **File › Options › Trust Center › Google Drive OAuth client ID**. The ID is public and
   saved in browser preferences; access tokens remain in memory.

Google prompts for Drive write access when you first save. The consent screen may show an
unverified-app notice until the OAuth project is published or your account is added as a test user.
When the access token expires, connect again from the web app.

## Configure OneDrive for desktop

The desktop app uses Microsoft's `/consumers` authority. Register the app for **Personal Microsoft
accounts only** (`Consumer`); a `Consumer` app cannot use `/common` because that endpoint requires
an audience of `All`.

1. Register an app in [Microsoft Entra](https://entra.microsoft.com/) for personal Microsoft
   accounts and copy its application (client) ID.
2. Under **Authentication**, add the **Mobile and desktop applications** platform and register
   `http://localhost`. Keep the existing SPA callback for the web build; the desktop app returns to
   the loopback URI with a temporary port. Enable **Allow public client flows**.
3. Add the client ID under **File › Options › Trust Center › OneDrive OAuth client ID**, or pass it
   directly in the Release workflow. When the same Entra app is configured for both SPA and mobile
   and desktop redirect platforms, its `DOC4ME_ONEDRIVE_CLIENT_ID` repository variable can be selected
   there as well.
4. In **API permissions**, add Microsoft Graph delegated `Files.Read` and `Files.ReadWrite`.
5. Keep **Allow Doc4Me to use online services** on when opening a cloud file.

Doc4Me uses PKCE and the system browser. OAuth tokens stay in process memory and a private
temporary curl config, which is removed after each request. Tokens aren't saved in preferences and
are discarded when you quit Doc4Me; reconnect after restarting.

## Supported files

The picker shows the document formats Doc4Me can open. Google Docs are exported to `.docx` before
opening. Google Sheets and Slides are not opened as documents. On desktop, OneDrive saves `.docx`
files in place. Google Drive saves native Docs and `.docx` files in place on desktop and web. For
legacy `.doc` files, Save creates a `.docx` copy beside the original. Web cloud downloads and saves
are limited to 128 MiB.
