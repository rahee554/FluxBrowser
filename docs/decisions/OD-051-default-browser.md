# OD-051: Flux is a browser for Windows, and takes links from other programs

**Status:** Requested by the owner in chat on 2027-01-01. How it is built was chosen by the implementer.

Owner chat, quoted:

- "wana use claude in chrome but this issue and browser should be register as a default browser as well"
- "is our flux considered a broser by the windows or not"

| # | Choice of the implementer | Why |
|---|---|---|
| 1 | The installer registers Flux for the current user (`http`, `https`); a portable copy and one built from source do not | A portable copy may be gone tomorrow, and Windows would still point to it |
| 2 | Flux never makes itself the default browser. Settings, General opens the page of Windows for it | Windows leaves that choice to the user alone |
| 3 | A link opens as a normal tab of Main, in front, whatever was in front before | It must not land among the sign-ins of another account, in a private tab or behind a lock |
| 4 | Only web addresses come in; nothing after the address on the command line is read | Any program can start Flux with anything |
| 5 | Files (`.html`, `.pdf`) are **not** registered | Flux opens no files from the disk. Opening them would be a decision of its own. Since 2027-01-02: [OD-052](OD-052-pdf-and-svg-files.md) for `.pdf` and `.svg` |
| 6 | An agent cannot open that page of Windows | As with every choice about the computer |
