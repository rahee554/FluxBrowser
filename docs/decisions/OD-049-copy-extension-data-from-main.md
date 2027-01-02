# OD-049: Copy an extension's sign-in and settings from Main into another profile

**Status:** Requested by the owner in chat on 2027-01-01. How it is built was chosen by the implementer.

Owner chat, quoted:

- "in a locked profile it says login in bitwarden why???"
- "THe extnetins can be installed in onces and share between profiles as we share normally whenever needed"
- Asked "Should I build 'Copy sign-in and settings from Main' ...?": "yes but has options in settings i guess allow it .. because we use it
  hat way we will have less overhead no dupplicate exetntions in 2 separate profiles.."

This is an exception to "nothing leaks between sessions": here the user sends it, one extension and one session at a time.

| # | Choice of the implementer | Why |
|---|---|---|
| 1 | A copy, not one shared extension | WebView2 gives each profile its own running extension. The package is on the disk once already |
| 2 | Switch `ext_share`, off by default; then a question before every copy | The owner asked for a setting; the target's own data is replaced |
| 3 | Only from Main, never to Main | One direction is easy to understand, and nothing comes out of the secret profile |
| 4 | Never into a private tab, nor into a locked profile | Extensions do not run there, or nothing may be written there |
| 5 | `storage.local` and `storage.sync` only | That is where sign-ins are kept. `storage.session` is a vault's open state: it still asks for the master password |
| 6 | Agents can neither copy nor switch it on | It moves sign-ins |

Not solved by this: memory. Each profile still runs its own copy of the extension. "When it is needed" (OD-047) and "Works on" (OD-048) save it.

## Addition, 2027-01-01 (owner chat)

The owner: "when clik copied means copied.. then it should say revoke. button if disabled then dont show the copy button and can be used extention only when required else disabled in that..our goal is performance and speed."

| # | Choice | Why |
|---|---|---|
| 7 | "Revoke" deletes what the extension saved in that profile or session; Main is never touched | Undoes the copy. Only for a copy that is on record (`Ext.copied`, with the environment it went to); under another proxy or DNS server it is refused, as that data is elsewhere |
| 8 | Copy is offered only where the extension is switched on | A copy elsewhere would do nothing |
| 9 | In profiles an extension starts when it is needed, like in isolated tabs | The owner's goal: speed and memory. This solves most of what is said above about memory |
| 10 | Agents cannot revoke | It deletes sign-ins |
