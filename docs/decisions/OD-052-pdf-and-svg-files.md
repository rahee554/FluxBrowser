# OD-052: Flux opens PDF and SVG files, and Explorer shows their content

**Status:** Requested by the owner in chat on 2027-01-02. How it is built was chosen by the implementer. Replaces point 5 of
[OD-051](OD-051-default-browser.md) for these two kinds of files.

Owner chat, quoted:

- "Can be registered properly as a file viewer for PDF and SVG and it should have capability to show preview of that file wit flux
  brower mini icon on the corner [...] and should be able to shown in the context menu of open with etc.. install it properly that
  the system should know about it"
- "if possible preview the content of that files as well.. not just icon if preview not available then the icon"

| # | Choice of the implementer | Why |
|---|---|---|
| 1 | Only `.pdf` and `.svg`. Not `.html` | Asked for. A web page from the disk can do more than a document |
| 2 | Each file by itself: only what Windows hands to Flux, and what was open in a tab the last time. Websites, typed addresses, agents, extensions and session files get to no file | Opening one document must not open the disk |
| 3 | A file opens in a normal tab of Main, as a link does. It is not written into the history | As OD-051 point 3. Names of files are private |
| 4 | A drawing may show pictures from its own folder and the folders there, and load nothing else of the computer: no scripts, frames or style sheets. Nothing at all from a server (`file://server/...`) | It must not read other files; Windows would sign in to that server as the user |
| 5 | Previews are made by a small DLL of our own (`crates/flux-shell`) with what Windows has: `Windows.Data.Pdf` and Direct2D. No new library | Explorer shows content only through such a part. Windows runs it in a process of its own |
| 6 | Previews appear only for files whose program is Flux | The previews of other programs are not taken away from them |
| 7 | Direct2D leaves out texts, style sheets and pictures in SVG files. Such a file gets the icon, not a wrong picture | A library that draws them all (`resvg`) would be a new dependency: open to the owner |
| 8 | Only the installed Flux, not the portable copy. Flux does not make itself the program for these files | Windows leaves that choice to the user alone |
