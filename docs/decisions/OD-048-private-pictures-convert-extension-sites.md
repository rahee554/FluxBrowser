# OD-048: Pictures of private tabs, converting a tab, extensions for certain websites

**Status:** Requested by the owner in chat on 2026-12-31. How it is built was chosen by the implementer.

Owner chat, quoted:

- "and in private tabs the preview of the screens should be hidden or blurred per tab setup will be set per tab.. properly" and "because that
  way pricate data shwos in while ctrl tab changing the tabs"
- "A single tab can be convertable to isolated as well as can be converted to private or converted to main or convert between the isolated
  tabs.. ETC.."
- "Some extentions we can stick to only some sites and will never be used with others so that way we can save memory aswell.. and some
  extention only for some profiles based"

| # | Choice of the implementer | Why |
|---|---|---|
| 1 | Private tabs are hidden by default, not blurred | The request is about private data on the screen |
| 2 | A converted tab loads again in the new session, with a new id | Nothing of the old session may come along |
| 3 | Tabs of the secret profile cannot be converted out of it | Their address and title would be kept outside the lock |
| 4 | An extension rests two minutes after its last website is closed | A click on a link must not stop it |
| 5 | Flux narrows its own copy of an extension; a folder of the user is never changed | It is the user's folder |
| 6 | Agents can use none of the three | Each decides what is private or where extensions run |
