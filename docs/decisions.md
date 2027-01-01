# Decisions

## The window is drawn with egui

The choice was between extending the Direct2D drawing code of Task Manager and using a Rust toolkit.

| Needed | Direct2D code | egui 0.38 |
| --- | --- | --- |
| Selecting and copying across messages | would have to be written | built in, tested |
| Text input with IME | would have to be written | built in, IME not tested |
| Markdown, tables, code colours | would have to be written | `egui_commonmark` |
| Streaming and long chats | would have to be written | 600 messages: about 5 ms a frame in a debug build |
| Glass look | already there | own blurred copy of the desktop picture, see below |

Rust has not fallen short so far, so there is no web screen.

### The look

Neutral glass over the blurred desktop, dark unless the user wants it light, after the control centre of phones and the ideas of Apple's Liquid Glass. All colour comes from the desktop picture. Amber and red are kept for warnings and errors.

Three ways to get the blur were tried on a real screen:

| Way | Result |
| --- | --- |
| Windows acrylic (`DWMSBT_TRANSIENTWINDOW`) | shows what is behind the window, but mixes in grey; Windows makes it plain when the window is not in use |
| `Windows.UI.Composition` with the host backdrop | strong colours, but Windows draws it over the app's own content, so it would need a second window that follows the first |
| **Own blur of the desktop picture** | strong colours, also without focus and when maximised. It shows the desktop, not other windows |

- The picture is blurred once, on a small copy, and again only when the desktop, the screens or a Windows setting
  change. Nothing runs in between, except that a slideshow is looked at every 20 seconds.
- If the picture is missing or cannot be read, the copy that Windows keeps is used, else the desktop's own colour.
- The lighter the desktop, the more light is taken away, so white text can be read over a white one. A test tries 125
  colours in all strengths and asks for a contrast of 4.5 at least.
- **Glass strength** (clear, normal, solid) is the only setting. It is solid by itself when Windows has transparency
  off, or while the battery saver is on.
- Another test looks for hues in every colour that egui uses, so a new version of it cannot bring one back.
- **Light and dark** are one set of names in `look.rs`, and each gives its colour for the window as it is drawn now. The flag belongs to the thread, because one thread draws. Light came later,
  so every dark colour has its old value. `tests/screens.rs` walks through every screen in both. With `SHOTS` it makes pictures, and those of the dark window were equal to the ones before, to the pixel.
- **Zoom** is egui's own, with its keys, and Vriksh only keeps the number between 80 and 160 percent. More leaves no room in the smallest window.
- **Letters** come from a short list of fonts that Windows or Office brings. Only those that are on the PC are offered.
- `cargo run --release --example look <folder>` draws the pictures with a made-up project.

![The main window](screenshots/look-main.png)

### Known pitfalls

- **Selection covers drawn messages only.** Messages far outside the view are not drawn, so a selection
  that runs over many screens can miss some. Each reply also has a Copy button.
- **A drawing fault can still close the app.** Broken agent messages are caught, but in one test a fault
  inside egui's own drawing ended the program in spite of the guard. Chats are saved as they arrive.
- **No video inside the window.** Videos have to be opened in another program.
- **IME:** Plain Enter sends the message. Shift+Enter inserts a line break. Whether Enter only confirms a word while an IME is open is untested.

## Agents

- **The official programs do the work.** Vriksh starts them and talks to them. It never reads, copies
  or stores a sign-in.
- **Codex accounts are separate folders.** Codex 1 uses the normal Codex folder. Codex 2 and 3 have their
  own under Vriksh's data folder. The app never changes account by itself.
- **Stop ends the agent's whole process tree.** Codex otherwise leaves its command running. The next
  message resumes the conversation.
- **Its own Codex.** An older Codex can be refused the newer models. A copy in `tools/` is taken first,
  then one that **Add agent** got, then the Codex on `PATH`. An installed one is never changed.
- **Codex's sandbox.** The app starts Codex with `windows.sandbox="mxc"`, for its own runs only. It needs no
  extra Windows accounts and no admin prompt. The older "elevated" sandbox could not always be set
  up. The likely reason is another program that has registered itself as owner of its accounts.
  Checked with 0.180.0: writing in the project works; writing elsewhere, writing in read-only mode and going
  online are blocked; ending Codex ends its command. If `mxc` does not work, the app says so and asks.
  Nothing runs without a sandbox unless the user allows that step or turns off all checks.
- **A new agent version is tried before it may act** (`trial.rs`, `trials.rs`). A version other than the tested one runs in an empty folder, with an empty sign-in folder and a stand-in for the model on
  this PC. The stand-in asks for one small file twice. The first time Vriksh says no, the second time yes. So a trial costs nothing and says whether questions still reach the user. If it failed, the
  agent only talks: it starts in its reading mode, and the core turns down every request by itself. The user can overrule that for this version. A trial that could not tell gives a warning, as every untested version did before.
  All four real programs were tried this way in every mode, on Windows and on Linux.

**The first three modes of every agent have the same names:** Ask first, Edit freely, No checks (`LEVELS` in `agent.rs`). The ids and what they do are the agents' own, so older chats keep their mode. What
only one agent has comes after them. Codex got a mode for the first name: its limits are those of "Read only", but the tools of the user are there.

**A mode has the name of what it does.** "Ask first" means that the user is asked before a file changes. Codex has no such question in its usual mode, so that one
is called "Edit freely". When a switch leads from the first to the second, the chat says so in one line.

## Accounts and models

- **Signing in needs no project.** Codex then runs in the empty folder `sign-in` of the app's data folder, only for
  its account. No conversation is opened there and no prompt is sent.
- **The sign-in page** opens in the usual browser, and its link can be copied for another browser profile. The link
  is kept in memory only.
- **Signing out** asks first and goes through Codex's own `account/logout`, for that account's folder only. For
  Codex 1 that is the usual folder, so other programs that use it are signed out too, and the question says so.
- **When Codex answers 401**, the sign-in card is shown and the text goes back to the message box.
- **Model numbers** come from what each agent reports, never from a list in the app. Claude Code tells its models in
  `initialize`, and the one its settings pick in `get_settings`. Both work without a prompt.
- **Only real models and efforts are listed.** There was an entry "Usual" for what the agent uses when nothing is picked. Now the app asks the
  agent for it and keeps its real name in the chat, so that a later change of the agent's own setting does not move an old chat to another model.
  A new chat takes the model and effort that were last chosen for that agent.
- **Claude Code** comes from the app's own `tools` folder when it is there (`scripts/get-claude.ps1`, one fixed
  version, checked), else from the PC. Its auto-update is off for the processes this app starts only.
- **Two versions share one set of settings.** 2.1.358 and 2.1.212 were started in turn on one PC. `settings.json`
  stayed the same. In `.claude.json` only saved lists, costs and a version mark changed, and both still started
  signed in. The older one leaves its saved list of models behind, so the newer one may show a shorter list
  the first time after it.
- **Skills:** newer versions mark what comes with Claude Code as built in. Those are listed after the user's own.
  Controls for the terminal window, such as `/model`, are left out because the app has its own.

## At a limit

The chat pauses and asks who should carry on. Switching accounts or agents leaves the history and draft in
the same chat. A divider records the switch. The old agent disconnects and the new one starts with its
usual approval checks. Only the next send includes the handover and the start described under project.md.
The app keeps the full saved chat locally.

**The handover** (`tab/handover.rs`) follows fixed rules, without a model. An agent that knows only a part does the wrong thing, so it is complete rather than short:

- The first two and the last two messages of the user are whole, with their pictures. Those between have one line each, the newest 40 of them.
- The newest reply is whole. Of the others only the end is told, or the line `In short:` that agents write below a long answer.
- One message has at most 16,000 bytes, and says so when it is shortened. Every message has its number, the same as in `earlier_messages`.
- Of a reply that was cut off goes along everything that was said, and each step in a line, in their order. If the next agent is cut off too, both replies
  go along, until one is finished. A line in the chat ("The agent could not finish this reply.") keeps this for a restart and a second switch.
  The limit is 60,000 bytes for the words, about 17,000 tokens, and the newest 60 steps. What is left out is named with its numbers.
- The changed files, and the commands that failed and did not work later, with the last line of what they said. Both come from the steps, so files that
  a command changed are not in it.
- **What fits the request** (`relevant.rs`): parts of `context.md` and of the messages between, at most 3,500 bytes. Rare words of the request count
  most, a number alone counts little, words of the user count more than those of an agent, and being new only decides between equals. A
  request such as "continue" is looked up by the open tasks and the last real request. Lines that no longer hold are never given.
- What the user asks now comes last, whole, and only once. Nothing is deleted.
- `earlier_messages` (`earlier.rs`) reads the rest: only this chat, only reading, at most 3,600 bytes for each call, and a long message in parts.
  It is there only in a chat that changed hands. The last 3,000 bytes of what a command said are kept for it (`step_outputs`), without what looks like a key.

**Going on when the limit starts anew** (`tab/resets.rs`) is only done when the user asks for it, once, and with the same account. Claude Code says the time with the limit. Codex says it with the use of its limits,
so the latest reset of those that are used up counts. It waits one minute longer, because clocks differ. A message of the user, another agent, going back or closing the tab ends the plan. After a start of Vriksh that came
too late it asks, because nobody expects a chat to begin work hours later. After a sleep of the PC it goes on when the PC wakes, because the user left it open for that. If another chat works in the same folder, it waits for that one. A request that got no answer is sent again, else "Go on where you stopped.".
At another limit the user decides again.

**Where it goes.** Codex gets Vriksh's part with `thread/inject_items`, just before the message, so the chat in the user's Codex account shows and
is named after what they wrote. This was tried with the real Codex 0.180.0 against a stand-in for the model: it is sent once, and is still there
after the conversation is opened again. A version without it gets everything in one message. It is not put into `developerInstructions`: they
would have to be the same at each start, and text of a chat should not have the rank of instructions. OpenCode gets it as a part
for the agent only (`audience: ["assistant"]`), which it does not show as the user's words. Claude Code has only its system prompt for that, which must be
given again at each start, and nothing is known for Grok Build. Both get one message, as before.

## Workspace and dictation

The left sidebar lists saved conversations and projects. Search matches chat titles, project paths and
message text locally in SQLite. Each side remembers its own width and visibility. Account usage is shown only when reported by an agent during this run.

The title bar uses a dark overlay. On the native Glow renderer, a reduced copy of the chat behind it
is enlarged with linear filtering. Offscreen previews and solid mode use an opaque header.

**Tabs** (`strip.rs`) stand in the title bar. The column at the right shows the same chats and is a choice in the settings, so `sessions` stays.
Both draw how a chat stands with `sign`. Tabs share the room between 124 and 210 points each and scroll below that, and the open one is brought into
view when it changes. Room for one more button is kept before those of the window.

**Ctrl+Tab** waits until one second after the last letter. The message box nearly always has the focus, so its focus cannot mean "typing".
A recording would be lost with a change of chat, so it does nothing then either.

**The name of a chat** (`naming.rs`) comes from the agent that answers: the first message asks it to begin with `<chat-name>`. A request of its own
would start a second program and pay for the message twice, and this costs about 45 tokens once. The tag is cut out as soon as it is whole
and hidden while it arrives. Without it, the first words of the user stay the name.

**Lists that open** use `look::unfold`: it measures the list, clips it below its line and moves it down. It obeys the Windows setting for animations.

The microphone slides to the end and turns into the tick, and the plus turns into the cross, in 0.24 seconds. Both can be pressed at once where they
are going to be. Escape discards a recording before it does anything else. The microphone starts only on a click. Audio stays in memory and is limited to five minutes per recording.
A thread of its own holds the microphone, because a window that is minimised is not drawn. It also lets go when
the window is minimised, as nobody sees then that it records, and when the PC sleeps. What was said is kept.
The app sends mono 16 kHz PCM to a local whisper.cpp process over stdin. The result is editable before
sending. Changing chats discards an unfinished recording or pending result.

**Without an NVIDIA card** (`whisper.rs`) it is the same release of whisper.cpp, built for the processor, with the model `base` (**Quick**) or `small` (**Exact**). Measured on GitHub's machine
with 4 threads, which is slower than most PCs: 11 seconds of speech took 7 seconds with `base` and 27 with `small`, and `tiny` needed 3 but misheard short sentences. So `base` is the
first choice, and the window promises no speed. It shows how long the last text took on this PC.

**Words while one speaks:** a thread reads the sound since the last pause again and again, and rests as long as each reading took. Whisper is told how short the sound is (`-ac`), which
halves the time and costs some accuracy. At a pause the part before it is finished. Without a card that part is read as exactly as possible and not again, so at the end only the rest is left.
With a card everything is read once more at the end, exactly as before, and the reading of the first words is ended first, so nothing gets slower. If one quick reading takes over 5 seconds, only pauses bring words.

## The steps of an agent

Steps that follow each other are one section, closed at first: "Running commands" with the present step, and later "Ran 8
commands" with how many failed. Questions stay outside of it. A command is shown without the shell around it, and its
details have all of it. Another agent that was asked keeps a card of its own, because its answer matters.

**What a command says** (`said.rs`) is shown from its end, at most 3,000 bytes. The last line is held back until it is complete, because half of a key is not known as one. Codex sends it bit by bit, OpenCode and Grok Build all of it each time,
and Claude Code only at the end. It is made ready only while the section is open, so a very loud command costs nothing. What is kept in `step_outputs` is read when the step is opened.

**Helpers of an agent** (`Event::Within`, `tab/inside.rs`) are shown below the step that started them, because they have no place among the agent's own. Claude Code names the step, Codex gives each helper a conversation of its own, and
what comes before its step is known waits for that. For ACP agents that use another conversation it is the step that runs. A helper of a helper stands with the first one. The last 200 things are kept. Neither the handover nor the memory has
them: the agent itself got the answer.

While the agent works, an agent without a plan of its own shows its last six steps as short points at the end of the chat. They come from its steps, so they cost no tokens.

## project.md

Notes go into labelled sections between hidden markers, and only sections with something in them are made. Text outside
them is the user's and is not changed. The Memory menu can undo the last change of both files.

**Two files.** `project.md` is what every agent must know, and it is sent whole at the start of a conversation. The part of a chat stands below a hidden
mark with its number. Vriksh takes out the right one, so no agent has to look for it, and of other chats only the names are told.
`context.md` is everything else. A line that is replaced and a task that is done move there. Text of the user's own goes along up to 3,000 bytes. When there is
more, or when more than about 4,000 tokens are sent, the chat says so. After such text was moved, agents are asked with each message to put its rules, decisions
and open tasks back into `project.md`, until a block says `"sorted": true`. A `context.md` that Vriksh did not make is left alone, and `.vriksh/context.md` is used.

**A page of an earlier version** is rearranged when the next note is written. Before that every line of it is looked for in the new
files, and if one is missing nothing is written.

**How agents work** (`manners.rs`) is a setting, "working style". New users get the agent's own way. Whoever had agents or chats before 0.25.0 keeps the short style:
the rules of Ponytail at its level "full", from a fixed commit, and short answers. They cost about 900 tokens in a
conversation. A change restarts the agent of a chat with its next message. OpenCode and Grok Build are told once when a conversation begins, so chats from before go on without them.

**Only what is worth it is saved.** A plain question leaves nothing behind. Something is saved when files of the project
changed in that turn, or when the agent says why it matters: the user decided something, something was learned, or the user
asked for it. A liked result counts too. `changed.rs` compares the times of the files, because commands change files and no
agent tells about that. It leaves out what tools make for themselves, and gives up after a quarter of a second. Then only
the agent's own word about changed files counts. A file that another program changes in the meantime counts as well.

**"Saved to project.md", or to context.md, opens** and shows the reason and the exact lines. Its Undo takes out only those lines.

**Memory under a reply** shows the new rules, matches and handover Vriksh included with that request. The text is captured when the
request is made and filtered for secrets. It stays in the local chat database with the reply, including on a branch. The token count
uses the same estimate as handovers. It covers only the displayed text. An agent may already have rules from earlier messages.

**Review memory** checks local files on demand. A version in Cargo.toml or package.json, a missing relative path, overlapping rules
and evidence of completed work give suggestions. Similar wording can mean different things, so each change needs a click. Vriksh
checks the evidence again under the memory write lock and keeps a copy for Undo. The same review can copy instructions from the
two root files AGENTS.md and CLAUDE.md. Instructions in subfolders belong to those subfolders. Imports are one-time copies.

**Rule endings matter.** Vriksh saves new rules in full. For a shortened old line it offers a replacement when one full entry
matches in the saved history. A short follow-up can use a word from the previous request or one distinctive term, within the
existing 700-byte limit for matching notes. These checks run locally without an agent call.

**Auto compact** in the long memory warning uses the current agent to pick numbered historical notes to move. The app alone
writes the files. It copies selected lines into searchable context word for word and removes only exact duplicates of active notes.
It checks that both files are still the same before saving. The result lists each change and estimates the size of the next handover.
Undo restores the saved pair of files if neither changed again.

**A project.md that Vriksh did not make** is asked about once: add below, use `.vriksh/project.md` instead, or save
nothing. The notes wait until the answer, which is kept for the project.

If the page cannot be written, its notes wait in the app's own database and the chat says why. They are written
when the user presses "Try again", when a later task ends, or when a chat of that project is opened again.
Windows' "Controlled folder access" blocks unknown programs in folders such as Documents, and answers "file not
found" (error 2) although the folder is there. The app tells the two apart.

**Key facts** are named entries, such as "Website: ...", at most about 300 tokens together. A new value replaces only the entry with that name.
**The current state** has one line for each of the last four chats, so that chats do not overwrite each other. Older ones go to `state-archive.md`.

**Lasting wishes.** When a message sounds like one ("always", "from now on", "I prefer"), one sentence of 26 tokens reminds the agent to save it.
A wish never changes what needs approval: that is only set in the window.

**Few and short lines.** 30 in the log, 15 changes, 10 for what worked and 10 for what did not. Older ones go to an archive file. An agent can name a line
that is outdated, and the new one takes its place. The user's own rules and wishes are never dropped for that.

**Open chats stay up to date.** `Told` holds the lines that an agent was given, in the setting `told <chat>`. With each message they are compared with
the files, and only what differs goes along: new lines below the title of their section, and lines that no longer hold. Without a difference nothing
is added. What the agent wrote itself is no news to it, and neither is the part of another chat. A line that only moved is not taken back, and
neither is a page that is gone, as in another branch of Git. The lines count as known once the agent has answered.

**After a break** of three hours a message such as "continue" says nothing that lines could be looked up with. So the open tasks of the chat and the project come along, if the agent was not told them before.

**After an agent shortened its conversation**, its next message brings all of the opening again, also when Vriksh was closed in between. Claude Code
(`compact_boundary`), Codex (`contextCompaction`), OpenCode and Grok Build each tell it in their own way. The command `/compact` counts too, because not every
agent tells about that one. In the rest of the turn in which it happens the agent goes on without them. A chat from before version 0.21 gets the opening once more.

**Two lines that disagree:** agents are told that the lower one counts, and that the upper one belongs in `outdated`.

Instructions for the agent never change during a conversation, so it can keep
them ready and they are not paid for again.

## Projects

A project is a name with one or more folders, saved in the app's database. Agents work in the primary folder and
open the others only when the user asks. The others are not added as working folders, so the usual approvals stay.
Removing a project removes only its line: files and chats stay. A chat also keeps its folder, so an older version
still opens it. The database is copied once before the first change.

## Recipes

Liking a reply, or saying that it is good, makes the agent write down how the result was made:
goal, sample, final settings, steps, style, and what was turned down and why. Each recipe is a file in the
project's `recipes` folder with a link in `project.md`. Agents are told to open one only for a similar task.
Undo moves the file to
`.vriksh/removed` instead of deleting it.

A recipe with the same title replaces the old one, which goes to `.vriksh/removed` too and comes back with Undo.

## File changes and undo

`snapshots.rs` looks at the folders of a project before and after each turn. What differs is what the turn changed, whoever wrote it: an agent's own tool,
a command or a helper.

- **A database and not a hidden Git store.** The plan was Git. With it the user needs Git, one file that another program holds stops the whole
  look, line ends and filters of the project change what is stored, and thousands of small files are slow on Windows. So the copies are packed in
  `snapshots.db` in the data folder, each content once. It is a file of its own, because the chats are copied before each update.
- **The message never waits for it.** The folder is read when a chat with a project is opened, so before a turn only times and sizes are compared.
  A file that was changed after the turn began and before it was read is listed as "No copy". An older copy is never taken instead, because it could lack
  something that the user wrote.
- **Not copied:** files above 10 MB, the largest ones when a folder has more than 300 MB, and files whose name says that they hold keys. A
  change of them is listed. What Git ignores, folders such as `node_modules` and Vriksh's own notes are not looked at. A folder with more than 60,000 files is left alone, and the chat says so.
- **Undo writes the bytes from before,** keeps what was in the file until then, and so can always be taken back. It asks when the file was changed after the turn.
- **The memory follows** (`memory::follow`), because an agent would else read of files that are not there. With all files undone, what tells of the work goes: changes, what worked, how a part works, facts and where the
  chat stands, and a finished task is open again. Finished work that was never on the list goes too. With some, only lines that name one of them. The user's decisions and wishes, errors, recipes and the log stay. Each line that went is kept with the message, so
  Put back works after a restart. A line that somebody changed since is never touched, and a newer value is never replaced by an older one.
  Put back never goes over something newer. A file below a folder that has become a link is left alone. Neither works while an agent is busy in the folder.
- **Two chats in one folder** cannot be told apart, so there is no undo for the whole turn then, only for single files.
- **The agent is told** with the next message, because it would else believe in its changes. An agent that takes over reads it in the handover.
- **Not known:** what the user changed during the turn is listed like the rest, and the list says so. After a crash in the middle of a turn there is no list. A Git commit stays.
- Copies go after 30 days, or the oldest first above 1 GB.

## Hidden secrets

`secrets.rs` looks for known forms of keys, for values behind words such as "password", and for long random words. In the steps of an agent they
are replaced by `[hidden: 12 characters]` before the chat is saved. Older chats are covered in the window only, and what is stored stays as it was.
The handover, `earlier_messages` and the notes are covered too. A question before a step says that something is hidden, and **Show** uncovers
it, because nobody should allow what they cannot see. This goes by patterns, so it does not find everything. The user's own messages and
the replies stay as they were written.

## New versions

A new version waits in the folder `update` beside the app, with its checksum. It goes in at the next start, never while Vriksh runs. The
window says that it is there and has a **Restart** button, which asks first when an agent works or something typed was not sent. The chats are copied first. The new version has a minute to show its window. If it does not, the version and the chats from before
come back, and the new one is kept as `did-not-start.exe`. `scripts/build.ps1` puts a version there, or the user gets a public one:

**From GitHub** (`release.rs`, `app/updates.rs`). Vriksh asks GitHub's API for the latest release at its start and once a day, and loads `Vriksh.exe` only after a click. The size and the SHA-256
come with the answer, and the address must be one of this repository. That finds a broken or exchanged file, but trusts the GitHub account: whoever can publish there can publish an update.
A release has no file until its build is done, and until then it is not offered. A line that was closed stays away for that version. When Vriksh asks by itself and gets no answer, it says nothing.
A build with `own-logos` never asks, because the public version would take its place. A program loaded with curl has no mark of the web, so Windows shows its warning only for the first download.

## The installer

`scripts/installer.iss`, made with Inno Setup on GitHub's machine and tested there by `scripts/test-installer.ps1`.

- **For one user, without an administrator,** in `%LOCALAPPDATA%\Programs\Vriksh`. Only there can Vriksh go on updating itself.
- **It knows nothing of the data.** That folder is the same for the zip and the installer, so moving changes nothing, and removing keeps the chats.
- **It does not touch an open Vriksh.** The lock of the data folder says whether one is open, wherever it was started from.
- **It is a file of the release only,** never of the repository.

## On other PCs

- **No package from Microsoft.** The C runtime is inside the program (`.cargo/config.toml`), so it only needs what comes with Windows 10 and 11.
- **Letters stand for the agents.** The makers' logos may not be passed on without their permission. A build with the feature
  `own-logos` takes them from `crates/vriksh-app/icons/private`, which Git leaves out, and `scripts/build.ps1` does so when they are there.
- **Nothing has to be installed first.** Without an agent the window offers to get one. Without Git, Node.js, Edge or Chrome, the search model or Whisper
  only that part is missing, and the window says what it needs. The window itself needs OpenGL 2.

## Agents asking each other

The app offers each agent one tool, "ask another agent", over MCP.

- **The user is asked every time.** A chat can be set to automatic. New chats always start with asking.
- **One level.** The agent that helps does not get the tool.
- **The rules go along.** The helper gets the user's own text, the instructions, restrictions and corrections of `project.md` before its task, and nothing else of it.
- **Checks stay on.** The helper starts in the first mode of its kind, whatever the caller's mode is, and its questions
  show in the same chat. A chat that may only look gets a helper that may only look.
  When the chat asks before files change and the helper does not, the question says so.
- **Stop ends the helper too.**
- **@ and the name** of an agent in a message calls that agent (`at.rs`). Only whole names count. The present agent is told to ask it, and the question is left out once, because
  the user just named it. It still comes when that account has run out, or when the helper would change files more freely than the chat.
- **No silent change of account.** At a limit the caller is told to leave the choice to the user. Once a Codex
  account has run out in a chat, calls to any Codex account need a yes again, also when set to automatic.
  The app forgets this when it is closed.
- **This PC only.** The tool listens on 127.0.0.1. Every chat gets a new random token each time its agent
  starts. The token is never logged or put on a command line. The agent, and so the commands it runs, can
  read it, but it only opens that chat's own tool.

## Search in a project

One switch in the Memory menu, off for every project until the user turns it on. It gives every agent two
tools that only look things up, so they need no approval: `search_documents` and `code_map`.
Nothing is sent anywhere by the search itself. The passages that an agent finds become part of its
conversation, like any file it reads.

- **Documents.** PDFs, and text files of 4 KB or more. Each file is cut into passages, and
  [potion-base-8M](https://huggingface.co/minishlab/potion-base-8M) (31 MB, MIT) turns them into vectors on
  this PC, without a graphics card. Vectors and a word index are kept in `.vriksh/search.db`, with the
  name of the model: another model makes the file again. The model is meant for English.
- **Left out:** what Git ignores, hidden folders, `target`, `node_modules`, and files that look like they
  hold keys or passwords. This is a guess by name and by common key formats, not a guarantee.
- **Scans** have no text to search. The app names them. It does not read text from pictures.
- **A process of its own** reads the files. A file that ends or blocks it is skipped after two tries.
- **Code map.** [Graphify](https://github.com/Graphify-Labs/graphify) 0.9.133, code only, with its AI
  switched off and without the user's keys in its environment. Its `install` command and Git hooks are never
  used. Its files are in `.vriksh/graph`.
- **Updates** run after a task in which the agent used a tool, when a project is opened, and only for files
  that changed.
- **Git.** `.vriksh` (or `.combiagent` in older projects) holds a `.gitignore` of its own, so Git leaves the folder alone and the user's file is
  not touched. If Git keeps files from it already, the app says what to do.
- **Getting them** (`extras.rs`). uv makes a Python of its own inside the data folder and installs Graphify from a list with checksums, so no Python has to be there, and uv is deleted again. The model, Node.js and
  Whisper are single files with fixed checksums. Copies in `tools` beside the program, from the older scripts, are used first.
- **Without the tools** the app works as before.

## The name

The app was called CombiAgent until 24 December 2026.

- **The data folder is renamed, never copied,** because it holds sign-ins. It happens once, before the window opens, and
  only when CombiAgent is closed and there is no Vriksh folder yet. Otherwise nothing is changed and Vriksh does not
  start, because an empty list would look as if the chats were gone.
- **A sign-in does not depend on the folder's name.** Codex keeps it in `auth.json` inside its folder, and Claude Code does
  the same on Windows with a folder of its own. Codex set to use the Windows keyring would be different: its key is made
  from the path.
- **Codex lists its conversations with full paths.** After a move it says that there are none, so the app corrects the
  path in `state_*.sqlite`. This was tried with Codex 0.180.0 and a made-up key.
- **Projects keep what they have.** An existing `.combiagent` folder and the old markers in `project.md` stay in use. New
  projects get `.vriksh`. Notes from an agent are read under both names.

## Grok Build

Cursor became Grok Build on 30 November 2026, so the new program is connected and not the old one.

- **What it may do** is said when each conversation is opened (`yoloMode`, `autoMode`), both every time. Left out, the
  user's default for the terminal would count.
- **Plan mode** is chosen again before every message, because it leaves the mode when a plan is accepted. If that fails,
  nothing is sent.
- **Two of its answers are never given:** "always approve", which switches all checks off but calls itself a single yes, and
  "always allow", which would count in every later chat of the project.
- **Other agents' settings** are switched off. It can read rules, hooks, servers and even allow rules that were made for
  Claude Code, Cursor and Codex. Its own memory is off too, because `project.md` is the memory.
- **Signing in** happens with `grok login` in its own window. The app never sends `authenticate`: with an old sign-in that
  can open a browser by itself.
- **Who is signed in** is asked with the first step of the protocol (`initialize`), which costs nothing. The program has no
  command for it. A word it does not know is a prompt: `grok whoami` opens the sign-in page, or uses the limit when somebody
  is signed in. The real program showed this on 25 December 2026. It does not tell the address, so the app only says "Signed in".
- **The download** is xAI's own package on registry.npmjs.org. The program in it is packed once more with Brotli, which
  Windows cannot unpack, so `brotli-decompressor` is part of the app.
- **No sandbox on Windows.** The window says so when it is added.
- **Letters instead of a logo** in every version, as no permission for the logo was found.

## The browser

One browser on this PC for the agents of all chats, driven by Playwright 1.66.1. `browse.rs` decides what an agent may do,
`browser.js` does it in a process of its own, and `app/browsing.rs` with `app/downloads.rs` is the part in the window.

- **Every agent has it, in every mode, and there is no switch.** An agent opens it by itself when a task needs a website. It is one tool
  with a `do` field and at most 1,200 characters (about 300 tokens), and a test keeps it so. How it works comes with the first answer.
  The browser starts with its first use. If Playwright is missing, the card for it comes then, and the agent waits.
- **Edge or Chrome of the PC, with a profile of its own** in `%LOCALAPPDATA%\Vriksh\browser`. The user's own profile is never used.
  All chats share its sign-ins, and each has its own tabs.
- **A pipe and no port.** Through an open debugging port any program on the PC could read every page and cookie.
- **Sites on the internet open without a question.** Addresses on this PC or in the home network are asked about once in a chat, also when a
  link or a redirect leads there, or a name on the internet that points home. Playwright follows redirects without a word, so the
  script stops them itself before the other site is reached.
- **What cannot be taken back is asked about**: buttons that look like buying, sending, deleting, allowing an app or sending a sign-in, by their
  words. A link that only opens a sign-in page is not. In **No checks** they are not asked about on localhost, for trying out one's own app.
  Words can be missed, so this is a help and no guarantee. Names in other alphabets count as serious.
- **Passwords, codes and card numbers** are typed by the user only. Their fields are taken out of the text and covered in pictures.
- **Page text is marked** as not from the user, because a page can hold instructions for an agent.
- **A download asks for one thing: where.** A folder in the project that the agent names needs no question, except in a mode that only
  looks. The name is cleaned, nothing is overwritten, the file carries the mark of Windows for files from the internet, and nothing is
  opened or run. It waits in Vriksh's own folder until it is complete. Edge does not say when a connection breaks, so a
  download without a new byte for 45 seconds counts as broken.
- **Tabs.** The user can look at another tab while the agent goes on in its own. After taking over, the agent goes on where the user was.
  A chat has at most 12. The pop-up of a sign-in is a tab too, and closing it leads back to the page that opened it.
- **Sharp.** The large picture has one pixel for each of the screen: the page gets the size and the scale of its place, and a place below 1,024
  points gets smaller points. The stream of Edge ignores the scale, so it only says that something changed, and the picture is
  taken apart from it: up to 16 a second while something moves, and one without loss when it is still.
- **Sign-ins stay, as in any browser.** Edge keeps its cookies itself, also those that end with a session, because it starts as
  "go on where I was". Vriksh reads no cookie. It lets Edge close properly and waits up to 3 seconds for that. If the
  PC goes off or Vriksh is killed, a sign-in of the last half minute can be lost. A site can still end a sign-in.
- **A site that does not answer** is given up after 30 seconds. The time a question is open does not count.
- **Taking over** stops the agent before its next step, and it sees nothing until the user gives back. Closing the picture or going to
  another chat gives back too. What is typed goes through the pipe only and is kept nowhere.
- **Uploads, scripts, the camera, the microphone, places and notifications** are not offered. Sites that refuse such a browser are not tricked.
- **Everything ends with the app**, even when that is killed, because it is in the same job of Windows. The browser has no window.

## Notes and Git

`project.md`, `context.md`, `recipes` and `pasted-images` are the user's own notes. In a Git repository Vriksh writes them into `.git/info/exclude`, a list
that Git keeps only on this PC, so no file of the project changes. A `project.md` that Vriksh did not make is left alone. What Git keeps
already stays there, and the user is told once.

## The memory of all projects

`.vriksh` in the Windows user folder: `about-me.md`, `projects.md` and `projects\<name>.md`. `everywhere.rs` reads and writes it,
`remember.rs` brings what a chat learned, and `memory_page.rs` is the page and the card.

- **Only `about-me.md` goes out by itself**, once in a conversation and at most 2,080 bytes, about 600 tokens. When it is longer, the newest
  lines go. Lines that the project's `project.md` has too are left out. Without any line nothing is sent.
- **The rest is looked up** with one tool, `recall`: plain word matching, at most 2,750 bytes, about 800 tokens. The search model would need
  a start of its own and is not on every PC. An agent only learns of the tool when there is another project to find.
- **The cost** at three and a half letters a token: 174 for the instructions, 27 for the sentence about `recall` and 62 for the tool. The first
  two come once. How often a tool's description is counted is up to the agent. `examples/look_memory.rs` prints them, and a test keeps the first two small.
- **Facts about the user** are proposed when they ask for it, plain ones too. Unasked, only what stays true for months and helps in other
  projects. Lines about the user also count in a project that is kept out. What looks private is not proposed, and the chat says so.
- **Four tools of Claude Code are left out** in chats of Vriksh (`Workflow`, `ScheduleWakeup`, `ListAgents`, `ReportFindings`). Measured with 2.1.358 and a stand-in for the
  model: 8,250 instead of 11,960 tokens at the start. The tools of Vriksh and the user's own rules in the Claude settings work as before.
- **Claude Code's own memory is off** in the processes that Vriksh starts (`CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`), so that all agents share one.
  Its settings, what it saved before and `CLAUDE.md` files are not touched.
- **No extra prompt.** The app fills in name, folder and link. The agent adds a summary to its usual notes only when something important changed.
- **A line for `about-me.md` is a question**, with the exact words. It waits in the app, also after a restart. After a no, the same line is asked about again only when the user brings it up.
- **The user's words stay.** The app changes only its own lines, and Undo takes back only what that task wrote. The page does not write over a
  file that was changed elsewhere without a second click.
- **Nothing private:** lines that look like passwords, keys or mail addresses are not written, and names or tokens in a Git address are cut off. This goes by
  patterns, so it is a help and no guarantee. What the user types into the page is not checked.
- **A project that is kept out** is neither written nor found, and its agents do not have the tool `recall`: it works both ways. What was known goes to `.vriksh\removed`, and comes back with it. It still gets `about-me.md`.
- **A project that the user took out** comes back when something is learned in it, but not by its name alone.
- **When Windows blocks the folder**, the notes wait in the app, as for `project.md`.
- **Tests never use the real folder.** They name their own, and with `VRIKSH_DATA` set the folder is made in there.

## Tools for all agents

MCP servers and skills that the user adds once. `servers.rs`, `skills.rs` and `chosen.rs` in the core, `added.rs`, `keys.rs` and `tools_page.rs` in the app.

- **Vriksh runs the servers itself** and passes their tools on through its own server `vriksh`. Otherwise each agent would need the server in its own
  settings, would ask in its own way and would get the keys.
- **One question for one use.** Vriksh's card has the server, the tool and the whole input. The agent's own question is left out for the server
  `vriksh` only, and for nothing else.
- **"Allow in this chat"** counts for one tool, and ends with the chat, a change of agent, another command, another description or other inputs. For tools that run
  code the card says what it means. Whether a tool runs code is seen by its words, so this is a help and no guarantee. **No checks** does not ask. While an agent plans or may only look, it gets
  only the tools of which the server says that they change nothing. That is only a claim, so each use is asked about, and the card says so.
- **A server runs outside the sandbox of the agents**, with the rights of the user. The first run shows the whole command and asks. An exact version
  belongs in the command, so that a newer one is a new question. Later starts of `uvx` and `npx` are told not to load anything.
- **Off in a new chat**, because the descriptions are part of every message. The page counts about three and a half letters for a token. New or changed tools lose their tick until the user looks.
- **Long answers** come in parts of 8,000 letters, and `read_more` gets the next. Pictures pass to agents that take them.
- **Keys** are in the Credential Manager of Windows, the names in the database. No agent gets one. Their values are blanked in everything a server says, also in errors.
- **What a server says is only data.** It cannot answer a card, turn a switch or add a server.
- **Ends with the chat and the app**, in the same job of Windows as the agents. A crash, or a start that takes too long, ends with a message.
- **Blender:** `mcp-for-blender` 2.7.0, one in the whole app, with `DISABLE_TELEMETRY=true`. Another chat is told who has it. Tools that load or make things online are not
  ticked at first. If a Codex has a server for Blender in its own settings, it is left out in a chat with Vriksh's own. Its settings are never written.
- **Servers from the settings of one agent** are listed and can be taken over (`skills/servers.rs`). Only the names of their keys are read, never the values, so the user types each key once. The settings of that agent stay as they are.
- **A fitting skill** that is off in the chat is named in one line above the message box. That is decided on the PC, by the words of the message, and nothing is switched on by itself.
  The line goes when the sentence or the paragraph ends in which it came up, and stays away until the next message: who has not taken it by then does not need it.
- **An address** goes through the `curl` of Windows. Signing in to a server over the web is not offered.
- **Skills** are copied, and a removed one is moved to `removed-skills`. **Plugins** are made for one kind of agent, so their names are only shown.

### Calling a skill, and saving one

`slash.rs` and `save_skill.rs` in the app, `skills/written.rs` in the core.

- **One sign for all agents.** The user types `/name`, and `Tab::wired` turns it into what the agent knows. Tried on 29 Dec 2026 with the real programs and a stand-in for the model: Claude Code 2.1.358 finds a skill of Vriksh by its
  plain name, although it lists it as `name:name`. OpenCode 1.19.6 has skills among its commands. Codex 0.180.0 reads a skill only after `$name`, and takes `/name` for plain words. Grok Build is told which file to read.
- **Only at the start of a message**, because Claude Code and OpenCode know a command only there. A selected part of the chat goes below it.
- **Enter picks from the list, but sends a name that is complete.** After Esc the list stays closed until the slash is gone.
- **A skill that is off here** stands last in the list. It is switched on when the message is sent and not when it is looked at.
- **The draft is written by the agent of the chat** in a conversation of its own, which can only read, so nothing of it is in the chat. It gets the message and, below a reply, up to 8,000 letters of that. What looks like a password is hidden from it.
- **If the agent cannot write it**, the box has the exact words of the user, and says why.
- **On everywhere** is a row for the project `*`. A project that leaves it out has a row `not <item>`. Only skills have this, because the descriptions of tools cost tokens in each message.
- **An update keeps** the other lines at the top of the file, and the file from before goes to `removed-skills`.

### Finding servers and skills

- **The list of servers** (`registry.rs`) is the official one. It checks only that a name belongs to its publisher, so the publisher is shown, and the maker's own server comes first. Only npm and PyPI packages
  with an exact version, and addresses, are offered. A package that wants to tell the starting program something of its own is not, because that could load something else than what is shown.
- **What is found goes into the usual form.** So saving, the question before the first run and the question before each use are the same as for a typed one.
- **Skills** (`skills/shared.rs`) come as one package from GitHub, in the exact state that is shown. They are unpacked into a folder for looking, which is deleted afterwards. Signs that cannot be seen are shown
  as numbers, and what makes Claude Code skip a question or run a command by itself is said above the text.
- **Of a plugin** its skills and servers are taken, because they work for all agents. Its hooks and commands are for one agent and are left out, and so is a server that runs a file of the plugin.

### Signing in at a server

`signin.rs` follows the MCP rules of 2025-11-25: OAuth 2.1 with PKCE, a registration for each sign-in, and a way back to 127.0.0.1 that only counts with the secret word of this sign-in.

- **Everything must fit together,** or it stops: the server named in the description must be the one that is used, the place to sign in must name itself, all addresses are encrypted, and PKCE must be offered.
- **The pass is for one address only.** It lies in the Credential Manager in several entries, because one is too small. Changing the address or removing the server deletes it.
- **It is renewed** shortly before it ends, or once when the server turns it down. Two chats never renew it at the same time, because it can be used for that only once.
- **Without a registration** there is no sign-in, for example at GitHub. The user is told to add a key instead.

## Usage beside the model

The ring of 20 dots shows the fuller limit of the account, and the box all of them. Each dot is 5%, and a dot fills by its area, so 1% can be seen.
The colour goes along the colour wheel from blue at 0% over yellow at 70% to red from 90% on. The bars in the box do the same, each by its own limit. `usage.rs` in the core keeps them, `usage_box.rs` in the app draws them.

- **Only what an agent reports.** Claude Code answers `get_usage` without a prompt, and Codex tells its limits by itself. OpenCode and Grok say
  nothing, so the ring stays empty and the box says so. No sign-in file is read for it.
- **The last numbers are kept** for each account with their time. A limit that has been reset since is left out.
- **Tokens** are input, output and cache together, with the re-read part named. Claude Code and Codex tell a running total, so only the difference is
  added. When a conversation goes on, the total from before is not counted. OpenCode tells only its last step, so the sentence says "at least".
- An older chat has no numbers from before, so it says since which day it counts.

## The settings page

`settings.rs`. It takes the place of the sidebars and the chat, so there is room for more. A new kind of setting is one more `Section`: the
compiler then asks for its words, its icon and its page. Settings that belong together stand in one `group`.

- **Typed text is never thrown away.** Leaving the page or the section keeps it, and the list says **Not saved**. A restart asks first.
- **Escape** closes what is in front, and then the page. A button that leads to a chat closes the page too.
- **What the chat would say** is said here as well: problems at the top of the page, and the question of an agent below the list.

## When memory or a reply is damaged

- **Reading is generous, writing is strict.** `legible` reads a file with letters that are not UTF-8 as well as it can, and only agents get that
  text. It is never written back: writing still needs a clean file, and the notes wait until then.
- **One file at a time.** An unreadable `context.md` does not hide `project.md`. What cannot be read at all is said to the user before sending, and to the agent.
- **Finished tasks** of standalone chats go by the rule of `project.md`: at least two words, and exactly one line that begins with them.
- **A reply is written every two seconds.** The setting `turn <chat>` stands while an agent works, so a turn that ended with Vriksh is known
  at the next start and marked. The next agent gets what was said until then.
- **Notes that did not come** or were no JSON are asked for once, with the next message, and not by a message of their own.

## Scrolling with the middle button

`glide.rs`. Speed goes by time and not by frames, and 12 points around the click are still. While it is on, new text does not pull the chat to its end.

## The side chat

`beside.rs` draws the panel, `tab/side.rs` is what the chat knows. A side chat is a chat of its own in the database (`side_chats` names its main chat). It is not in the lists,
and goes with its main chat.

- **A status and a lookup, not the whole chat.** Each question comes with how the main chat stands at that moment, made by Vriksh without a model: the requests, the plan
  with its points, the latest steps with their times and the last words. Later questions bring only what is new. For the
  rest the agent has the tool `main_chat`, which finds messages by words or by number.
- **It says when it does not know.** The instructions ask for the number of the message something comes from, and for an estimate only from
  the points and times, named as an estimate.
- **It only reads.** It has no tools that change files, no project notes to write and no memory. Its questions never go into the main chat, so they cost
  nothing there.
- **A light start.** Claude Code begins with few tools and short instructions, and with the lightest model. The choice is kept for each account. The
  agent starts when the user begins to type, and ends when another chat is in front.
- **A selected part** goes along word for word with the number of its message, and is widened to whole words. In a message to the main agent it stands as a quote.
- **The browser** lives in the same panel. The panel opens by itself only for the first page of a chat, so closing it counts.

## Messages while an agent works

`tab/queue.rs`. A message written during a turn waits, and the user can give it to the agent at once.

- **Waiting is the default,** because it is the same as sending later: with notes, rules, likes and an undo of its own. Commands such as `/compact` can only wait.
- **Send now** uses `turn/steer` of Codex, and one more line on the input of Claude Code, which then takes it in after the running tool. OpenCode and Grok Build have not
  been shown to do this, so there every message waits.
- **It is shown in the chat when the agent has read it,** not when it was sent. Claude Code says so with `--replay-user-messages`. If the turn ends first, Claude Code
  begins the next one with it by itself, and Vriksh begins one too. Codex refuses it then, and it waits. Only one is on its way at a time.
- **It belongs to the turn it came into** (`added_messages`): one undo and one set of notes for the whole turn, and the next agent reads it as a part of the request.
- **Nothing goes out by itself after a stop, an error, a limit or a restart.** Claude Code would begin a turn with an unread message after a stop, so its program is ended
  first, and the message is back on hold.
- **A draft is saved once a second** in the chat database (`drafts`, `waiting_messages`). A message is always in one place at least: it is written to the new one before it leaves the old.

## Without the window

`background.rs` talks to Windows, `app/away.rs` decides. Tests put a stand-in for Windows in its place.

- **Only closing while an agent works is different.** Without one, closing ends Vriksh, so a new version is taken at the next start as before. The answer "Keep working"
  is remembered. "Stop and quit" is asked each time, because it cuts off work.
- **The window is hidden, not closed,** so nothing of the chats has to be built twice. Without an icon in the bar the window is only made small, so that there is always a way back.
- **One Vriksh for each data folder.** It holds `open.lock` as long as it runs, with or without its window, so an update never exchanges a program that runs. A second start finds the hidden window by
  the folder, and ends when that has answered. `exchange.lock` is held while a new version is put in place, so that no start in between takes the folder from it.
- **Notices** come from comparing how each chat stood at the last look with how it stands now, whatever ended it. None comes for a chat in front, after a stop by the user, or when the next waiting
  message is sent at once. They are taken back when the chat is seen or the question answered, and all of them when Vriksh ends, since a click could not open anything then.
- **Awake** means the system, not the screen, and a chat with an open question does not count. Windows forgets it with the program, so a crash cannot keep the PC awake.

## An agent that comes back

`tab/own.rs` and `own_chats.rs`. Agents have no memory of their own between requests: with each one, all of the conversation is read again.

- **Measured with Claude Code 2.1.358:** a new conversation and one that goes on send the same first 93 KB (its instructions and tools). One that goes on sends all of its old messages on top of it.
  So going on is not always the cheaper way.
- **The rule:** it goes on only if its old messages, and what is new, are not more than the handover, the files that were changed (at most 60 KB of each, 20 in all) and 1,000 tokens for looking around.
  Within five minutes its old messages count a tenth, because the services keep them that long. Without a known size it begins anew, as before. The user sees both numbers and can choose.
- **The size** is what the agent itself says after each step (`Event::Size`), without what it had at its first step.
- **What it knows** ends with the last message before another agent took over, and only counts when it had answered. The rules and folders it was told are kept with it, so it learns what changed in them.
- **A handover that the user changed** goes word for word. Nothing is added, because nobody could see that before.

## Other chats, and points

- `old_chats.rs` is a tool for agents: at most 3,600 bytes for each call, only reading, only the same folder. It asks the database each time, so nothing of a deleted chat is left anywhere. It is offered only
  if the project has another chat. Claude Code gets its name and reads the rest when it needs it. For the other agents its description is about 200 tokens.
- `points.rs` keeps the lines of the notes that say what was decided, refused or left open. Half of the words of a line must stand in one message of this turn or the one before, else it is not kept. No model is asked.

## Agents that rest

An open agent holds 80 to 500 MB of memory with its helper programs. T3 Code ends them after 2 minutes, and its users complain
about waiting. Vriksh ends one only by these three rules of the user (29 December 2026):

- **Only when the cheap time is over.** Anthropic keeps a chat ready for one hour after its last use on a plan, and for 5 minutes
  with an API key (https://code.claude.com/docs/en/prompt-caching). OpenAI names no end for Codex. So it is 65 minutes for both. For an agent that
  got no message since it started, the last message of the chat counts.
- **Never when something would be lost.** It stays while it works, asks, is called by another agent, waits for a limit, or has messages
  waiting. It also stays with helpers in the background (Claude Code tells the list), with a planned wake-up, with programs that it
  started after its first answer and that still run (Windows tells which are in its job; tool servers that need some seconds to start,
  and the helper that Codex keeps from its first command on, do not count), and when the user allowed something for the
  whole chat, because only the running program knows that. If any of this cannot be known, it stays.
- **Only where it was measured that a restart costs nothing.** OpenCode and Grok Build were not measured, so they stay. The numbers are
  in the table below.

It starts again when the user begins to write, not when they only look at the chat.

Measured on 29 December 2026 on the user's PC, with Haiku 5.5 and GPT-5.6-Luna at low thinking, in chats of 30,000 to 60,000 tokens.
Two chats of each agent got the same messages. One stayed open, the other was ended after each reply. The numbers are what the next
message read anew, and how much of the chat came from the cache:

| Pause | Claude Code stays | Claude Code restarts | Codex stays | Codex restarts |
| --- | --- | --- | --- | --- |
| none | 1,214 (97%) | 4,118 (93%) | 47 (99%) | 617 (97%) |
| none, again | 88 (99%) | 1,043 (98%) | 45 (99%) | 48 (99%) |
| 10 minutes | 214 (99%) | 84 (99%) | 31 (99%) | 31 (99%) |
| 65 minutes | 58,888 (0%) | 44,954 (28%) | 242 (99%) | 215 (99%) |

So after 65 minutes Claude Code reads everything anew even when it stayed, and Codex reads nearly nothing anew in either case. The 28%
are most likely the common beginning that the other chat had read 6 seconds before, and no gain of the restart. Every restarted chat still
knew what was said. The first word came 1 to 2 seconds later with Claude Code and 2 to 4 with Codex, which is why the agent starts
when the user begins to write. It was one run, with light models and no longer chats.

**Shortening.** After the hour, the next message pays for the whole chat again, whether the agent stayed or not. Claude Code shortens
chats of 200,000 tokens and more by itself after about 54 minutes, but only in a terminal
(https://claude.com/changelog/claude-code-idle-compaction). Vriksh asks for the same with `/compact`. With 200,000 tokens, reading them once more from the cache
costs about as much as 20,000 fresh ones, and reading them all anew about 400,000 at the price of an hour. Below that size, and for Codex, there is little or
nothing to save, so nothing is done. It does not happen close to a limit, and
only with an account that has limits, because without a plan the cheap time is only 5 minutes. It happens once until
the user writes again. Tried with the real Claude Code and a chat of 62,000 tokens, the next message read 43,000. What Claude Code itself
says after shortening is less (13,000), because it leaves out its own rules and tools, so the chat tells the number of the next real message.

## Search in all chats

SQLite keeps an index of every three letters (FTS5, trigram), which works for every language and inside words. The index holds no
text, and each hit is looked up in the messages, so what is deleted is never found. With 100,000 messages a search takes 1 to 2 ms, and
took 60 before. Words of one or two letters are not in the index, so for them all messages are read, in about 10 ms.

A thread of its own searches, fills the index in small parts, and moves what was saved from SQLite's log into the file. The window
writes only to the log and does not wait for the disk (`synchronous = NORMAL`). When Vriksh ends in the middle, nothing is lost. When the
PC loses its power, the last second or two may be missing, and the file stays whole.

An older Vriksh can open the same chats. It only notes what changed, and the next start of a new one takes that in.

## Small things that turn

The ring at an agent that works was drawn as often as the screen can show, up to 165 times a second, for hours. Now it is 30 times, and
10 behind other windows. Words that arrive are gathered for a 30th of a second.

## Going back, and branches

`forks.rs` and `tab/forks.rs`.

- **Going back** keeps the chat with its name, folder, side chat and pins, and moves what came later to a new chat that is put away. The messages that move keep their ids, because files, points and memory find them by those, and the copies of
  what came before get lower ones: messages stand in the order of their ids. The agent's own conversation goes with them. No agent can cut its conversation short in the same way, so the chat begins a new one with the usual handover.
  An agent that was here only before that place keeps its own.
- **With the files** each change is taken back from the newest to the oldest, as with Undo, and the memory follows in the same way. A file that was changed while another chat worked in the folder stays, and is named.
- **A branch** gets copies, so nothing of it touches the first chat. Undo of files and memory stays where the work was done. A chat without a project has a folder of its own, so the branch says where the files are.
- Chats of a job have neither, because each works in a copy that belongs to the job.
- **Unread and put away** are tables of their own. A chat is seen when it is in front and Vriksh is the active window. Reading a chat that is put away does not bring it back, writing in it does.

## What a reply shows

`rich.rs`. The text of a reply is never changed, so copying, searching and handing over work as before.

- **Formulas** are drawn by RaTeX and resvg on a thread of their own, with limits for length and depth. A single `$` is also in prices and names, so between two of them there must be something that looks
  like a formula. What cannot be drawn stays as it was written. A formula in the text may reach a little into the gaps between the lines, because egui cannot move words that were placed before it.
- **Diagrams and pictures** are drawn by the reader process that also reads Word files (`--read-file`), with a time limit. It loads nothing that is named inside.
- **A picture from the internet** can tell its server who reads the reply, and an agent can be tricked into writing an address with private words in it. So it loads after a click only, and the place is
  named. Pictures on other computers of the network are never opened.
- **A chat saved as a page** has no scripts, loads nothing, and shows HTML of a reply as text.

## Files that are added

`office.rs` in the core takes the text out of Word, Excel, PowerPoint, LibreOffice, RTF, notebooks and e-books, and `tab/reading.rs` calls it in a process of its own. The message names the file and the copy of its text. Photos of iPhones
become JPEG. `heic-decoder` was chosen because it reads all kinds that were tried, also those with 10 bits.

The files of Office from before 2007 are read in `office/older.rs`: `cfb` opens them, `calamine` reads the tables, and Word and PowerPoint are read by about a hundred lines each, because no
small library in Rust does it. A drawing (SVG) is added as a file and as a picture. AVIF pictures are only named, because reading them would need a large library in C.

## Several agents on one job

`copies.rs` in the core and `app/jobs.rs`. Each agent is a normal chat that is started in a copy of the project, so everything a chat can do works there too.

- **A copy and not a Git work tree,** because it then needs no Git, and also has what is not committed yet. Files that Git ignores, installed packages and files with keys stay out. The history comes along
  if it is below 1 GB, so that an agent can look at it. What it commits there reaches nobody.
- **Edit freely is the start,** because nothing of the user can be lost in a copy. Commands are asked for as before. After the job the chat asks first again.
- **Taking files** uses the same store as the undo of a turn: the change is written down as undone and then done, so there is one way to write and one way back. A file that differs from the start of
  the copies in the project too is a conflict. It is told, and "All from" leaves it out.
- **Notes** wait in the database under the name of the copy. They go to `project.md` when files of that agent were taken, and are dropped with the job.
  Lines that name a file that was left wait until it is taken too. What the user decided goes in any case.
- **No chains:** the rule for asking another agent stays as it was. Each chat has one open question at most, and the one that is asked cannot ask on.
- **The browser** has tabs for each chat. A lock lets only one agent of a job act in it at a time.

## The to-do list

`todo.rs` in the core and in the app. Codex, OpenCode and Grok Build tell their plan by themselves. Claude Code offers no list in this mode, so it gets a small tool,
`todo_list`, with one text of a few words for each point. The instructions ask for it only from three steps on. Points are
drawn, and never sent back. With the next message the old list goes away.

## Git beside the chat

`git.rs` in the core and `app/git_view.rs`. Vriksh runs the Git of the PC, so its settings, hooks and sign-in count as everywhere else, and Vriksh never sees a password.

- **Only what is ticked is saved,** and nothing is thrown away: there is no button that deletes changes. "Put aside" is a stash of Git with the new files too, and comes back with one click.
- **Sending never overwrites.** When both sides have something new, the page says so, and the user or an agent joins them. A force push does not exist here.
- **Files that look like they hold keys** are named before they are saved or sent. The user may go on, because the check can be wrong.
- **It looks again** every few seconds while the page is open, and less often when Git takes long, because a large project keeps it busy.

## The terminal

`terminal.rs` and `app/terminal_page.rs`. Windows runs it (ConPTY), and `alacritty_terminal` keeps what is on the screen. Vriksh paints it.

- **It belongs to the project** and not to the chat, so it goes on when a chat is closed. It ends with Vriksh, with all that was started in it.
- **Agents do not see it.** Only "Give to the agent" puts its last lines into the draft, with keys hidden, and the user still has to send it.
- **Several pasted lines** are shown first, because each line would run at once.

## Free models

`free.rs` in the core, and `ollama.rs` and `app/free_page.rs` in the app.

- **Only through OpenCode.** The other agents use the models of their makers. Their programs could be led to other servers, but nobody promises that this goes on working.
- **"Free" needs two signs:** OpenCode says that a model costs nothing, and its service is known for free models. A cost of 0 alone also stands beside models that a subscription pays for. Models of
  Google get no mark, because the same key costs money once billing is on.
- **The words about limits and data** are written by hand with the day they were checked, and each service has a link. No list of a third party decides what the user reads about their own data.
- **Groq and Cerebras are left out.** An empty chat of OpenCode already sends about 8,000 tokens, which is all that Groq allows in a minute (measured on 28 December 2026). Cerebras only gives credits that end.
- **The key** is typed in OpenCode's own window (`opencode auth login --provider`), so Vriksh never has it.
- **Ollama is asked only while the page is open,** and only at 127.0.0.1. A model gets to OpenCode only after a click. Ollama gives a model little room by default, and OpenCode cannot ask for more. So
  Vriksh makes a copy with a larger one, named `vriksh-…`, which shares the large files. The model of the user stays as it is.
- **The provider is called `this-pc`** and not `ollama`, so that settings of the user's own stay as they are.

## The menu, the shortcuts and the message box

`app/menu.rs`, `app/shortcuts.rs`, `app/writing.rs` and `app/names.rs`.

- **One list of things to do.** The menu, the shortcuts and the settings read the same list, so none of them can name something that another does not know.
- **The terminal and a web page keep their keys** while the user is in them. Ctrl+C and Ctrl+W mean something there. Only the key of the terminal itself still closes it.
- **Keys that write something cannot be chosen,** such as a letter alone or Ctrl+Alt, which is AltGr. Neither can those for copying, pasting and undoing.
- **Ctrl+K and Ctrl+W no longer delete text** in the message box. egui took them from Unix terminals, and in other apps for Windows they open a menu and close a tab.
- **Enter sends while files are listed after @,** unless one was chosen with the arrows. An @ is also part of ordinary text, and a message must not change by itself. Agents and skills keep their Enter.
- **An earlier chat is named with its number,** and nothing of it is copied. The agent reads what it needs with the tool it already has, which costs fewer tokens.
- **A long paste becomes a file from 10,000 characters on.** The agent can then read parts of it, and it is not sent again with each turn.

## The usage page

`usage.rs` in the core and `app/usage_page.rs`. Limits are what the agent said last, with the time. Tokens are counted by Vriksh for each day, account and model, from 0.38 on: older chats only have a sum
without days, and guessing them would be wrong. "At least" stands where an agent told only a part. There is no price, because a subscription has none for a token.

## Reading aloud

`speak.rs` and `app/aloud.rs`. Windows speaks (`SpeechSynthesizer`), so nothing has to be downloaded and nothing is sent. Code and links are only mentioned, because nobody can follow them by ear.

## Colours and animations

Animations are one switch, off at first, so everything moves. A third choice that follows Windows was tried and left out: one switch is easier to understand.

A colour changes only the grounds and the strongest buttons. Warnings, errors and the colours of code stay. A test measures every colour, dark and light, over every desktop: 4.5 at least, and 7 for dim text with strong contrast.

## Scheduled jobs

- Each job gets a separate chat with its selected account, model, approval mode and project. Jobs due while Vriksh is closed are marked missed. A restart pauses interrupted work before it can repeat a step.
- A job advances after a completed turn. It cannot send another turn after its turn limit, elapsed time limit or reported token limit. The job pauses before spending more if a configured token limit cannot be checked from the agent's reports.
- A project job can run an optional check command approved when the user creates it. It runs in that project with the user's Windows permissions. Exit code zero completes the goal. Other codes can retry the last step within the limits. Agents cannot supply the command. The form warns that a check can execute code changed by the agent.
- Helpers still ask for approval in jobs. The approval card lets the user change the helper's model and effort. The side chat can put a recent excerpt into the main draft.

## Code review and screenshots

- The Git panel and chat share the same coloured diff. Side-by-side view pairs deleted and added lines. A line click adds a reference to the chat draft. The comparison between copies shows line numbers for each copy.
- Open file in the Git panel starts in the project folder. The editor handles small UTF-8 files, keeps their line endings and checks for newer changes before saving.
- Start, Test and Build open a new terminal. Cargo projects use Cargo commands. For npm, buttons match scripts in package.json.
- Pull requests use the user's GitHub CLI sign-in. Creating a pull request requires an already pushed branch. The app opens it as a draft by default.
- The browser marks a still frame. Window capture previews a visible window. Both attach through the normal draft flow.
