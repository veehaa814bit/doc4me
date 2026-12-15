# Open files from Google Drive and OneDrive

Doc4Me can open supported document links pasted in **File › Open**, or browse supported files in
the root of a connected Google Drive or OneDrive account. Desktop sign-in opens the system browser.
The web app signs in from a browser pop-up and uses the static OAuth callback page. Client IDs are
public; client secrets and access tokens are never stored in preferences.

The cloud link field accepts Google Drive file and Google Docs links, OneDrive share links, and
SharePoint-hosted OneDrive links. The provider browser lists up to 100 supported documents from the
account's root folder. Use a share link for files in another folder or a shared folder.

For Google Drive, opening requests `drive.file`, which limits access to files created by or
explicitly shared with the app. Existing Drive files and pasted links may not be accessible under
this permission; the current file browser does not provide a Google Picker to grant access to them.
Saving separately requests the broader `drive` permission.

## Save changes

OneDrive `.docx` files save back to the same file. Google Drive represents Google Docs as native
documents; Doc4Me exports one to `.docx` for opening and editing, then Save converts it back into
that same native Google Doc. A legacy `.doc` can be opened and edited, but Save creates a `.docx`
copy in the same folder on either provider and leaves the `.doc` original untouched.

Both desktop and web check the provider's file version before overwriting a cloud document. Web
downloads and saves are limited to 128 MiB per file. Cloud access requires **Allow Doc4Me to use
online services** in the Trust Center.

## Configure OAuth for GitHub Pages

GitHub Pages is a static site and uses public OAuth client IDs; it does not need or accept a client
secret. Register the Google client as a **Web application** and the Microsoft client as a
**Single-page application (SPA)** using the origins and callback below. Then run **Build Web App on
GitHub Pages** from `main` and fill in `google_client_id` and `onedrive_client_id`. The workflow
embeds these IDs only in the Pages artifact. To reuse them on later runs, add repository Actions
variables named `DOC4ME_WEB_GOOGLE_DRIVE_CLIENT_ID` and `DOC4ME_ONEDRIVE_CLIENT_ID`; workflow inputs
override those variables. These IDs are public and appear in the built web app. Never enter client
secrets.

- Google authorized JavaScript origin: `https://veevie55.github.io`
- Microsoft SPA redirect URI: `https://veevie55.github.io/doc4me/oauth-callback.html`
- Required delegated Microsoft Graph scopes: `Files.Read` and `Files.ReadWrite`

The web flow uses Microsoft's `/consumers` authority, so configure the Entra app for **Personal
Microsoft accounts only** (`Consumer`). The `/common` authority requires an app audience of `All`;
using it with a `Consumer` app causes Microsoft sign-in to fail.

The Pages app starts with the configured IDs, and those build-time IDs take precedence over older
client IDs saved in that browser. Its Trust Center hides the client ID entry fields; update the
workflow inputs or repository variables to change them. A separately built Web App does not receive
these workflow values and continues to use the client ID fields in **File › Options › Trust Center**.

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

Desktop requests `drive.file` to open files and the broader `drive` permission to save. It uses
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

## Configure OneDrive for the web app

The web app uses Microsoft Graph's authorization-code flow with PKCE and the `/consumers`
authority. Register it as a **Single-page application (SPA)** and select **Personal Microsoft
accounts only** (`Consumer`) so the authority matches the app's audience. The browser redeems the
code without a client secret.

1. Register an app in Microsoft Entra. Choose **Personal Microsoft accounts only** as the supported
   account type. This matches the web app's `/consumers` authority.
2. Under **Authentication**, add a **Single-page application** platform and register this callback
   for GitHub Pages:
   `https://veevie55.github.io/doc4me/oauth-callback.html`
   For another static host, register `<site-base>/oauth-callback.html`.
3. Under **API permissions**, add Microsoft Graph delegated `Files.Read` and `Files.ReadWrite`.
4. For the GitHub Pages app, pass the application (client) ID as `onedrive_client_id` when running
   the Pages workflow or set the repository variable described above. For a separately built Web
   App, copy it into **File › Options › Trust Center › OneDrive OAuth client ID**. The ID is public
   and saved in browser preferences; access tokens remain in memory.
5. Allow pop-ups for the site when connecting to OneDrive.

When the app is deployed below a URL prefix, it builds the callback from its own base path. Register
that full callback URI in Entra. The web app fetches the short-lived, preauthenticated download URL
Microsoft Graph returns for browser downloads. Tokens are discarded when the page closes; sign in
again after a new visit or when the access token expires.

## Supported files

The picker shows the document formats Doc4Me can open. Google Docs are exported to `.docx` before
opening. Google Sheets and Slides are not opened as documents. OneDrive saves `.docx` files in
place. Google Drive saves native Docs and `.docx` files in place. For legacy `.doc` files, Save
creates a `.docx` copy beside the original. Web cloud downloads and saves are limited to 128 MiB.
