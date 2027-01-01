# Changelog

All notable changes to Vriksh, newest first. The app was called **CombiAgent** up to version 0.8.0.

The first 16 numbers were given afterwards, from the Git history. Each one stands for changes that were finished
together. Dates are in Indian time.

## 0.41.2 - 2027-01-02

- The app is the same as 0.41.0. The terminal test presses Ctrl+C only once its program answers.

## 0.41.1 - 2027-01-02

- The app is the same as 0.41.0. A terminal test now waits until its program runs, so that GitHub can build the download.

## 0.41.0 - 2026-12-31

- Schedule a job in its own chat, run its steps in order and set limits for turns, time and reported tokens.
- Check a goal with a command you approve. A failed check can retry the last step while there is budget left.
- Choose the helper's model and effort when approving a call.
- Add a recent side conversation to the main chat draft.

## 0.40.0 - 2026-12-31

- Review changes in colour or side by side. Click a line number to add a reference to the chat draft.
- Open and make small edits to UTF-8 project files from the Git panel.
- Run Start, Test and Build from the terminal for Cargo projects and matching npm scripts.
- List, create and review pull requests using GitHub CLI.
- Mark a browser area or capture a visible window and attach the picture to a chat draft.

## 0.39.1 - 2026-12-31

- **Auto compact** in the long project memory warning. The agent picks historical notes to move into searchable context. Vriksh removes exact duplicates, keeps active rules and open tasks, and shows the changes with an Undo button.

## 0.39.0 - 2026-12-31

- **Review memory** in the Memory menu or Ctrl+K. Check the project version, missing files, similar rules and possibly finished tasks. Choose what to update or archive. Undo is in the Memory menu.
- Preview instructions from the project's AGENTS.md and CLAUDE.md and share selected rules with every agent.
- **Memory** under new project replies shows what Vriksh sent with the request, with approximate token counts. The details stay with the chat on this PC.
- New rules keep their endings. Short follow-ups can find notes using the previous request and related words.

## 0.38.0 - 2026-12-31

### Added
- **Ctrl+K finds everything.** Type a few letters of a chat, a project, a page of the settings, a skill or something to do, and press Enter.
- **Shortcuts for 18 things**, all listed under Settings, Keyboard. Click the keys of one to change them. New ones are for closing a chat and opening it again, going to a tab (Ctrl+1 to Ctrl+9), stopping the agent, the terminal, the side chat and others.
- **The up arrow brings back earlier messages** of the chat while the message box is empty. **Ctrl+S puts a message aside**, so that you can ask something else first.
- **@ also finds files, folders and earlier chats.** The agents stay first in the list and work as before.
- **A usage page** in the settings: the limits of each account and when they begin anew, and the tokens of today, 7 or 30 days for each account and model. The tokens are counted from this version on.
- **Replies can be read aloud** with the voices of Windows. Nothing leaves the PC.
- **Your own words for dictation**, such as names. **Hold Ctrl+D while you speak**, and let go to put the text into the message.
- **Colours for the window:** Ocean, Forest, Sand, Dusk, and one with strong contrast. **Less animations** is a switch under Settings, Look. It is off, so everything moves as before.
- Folders can be dropped on a chat, or added with **+**.

### Changed
- **A very long paste becomes a file** (from 10,000 characters on), and the message names it. Ctrl+Shift+V pastes it as it is, and the settings under Keyboard switch it off.
- Ctrl+K and Ctrl+W deleted text in the message box. They now open the new menu and close the chat. Other keys can be chosen for both.
- Whether things move is chosen in Vriksh alone. Before, it followed "Animation effects" in the settings of Windows.

## 0.37.1 - 2026-12-30

### Changed
- **The line that names a fitting skill goes away by itself** when you end the sentence or begin a new paragraph, and does not come back in that message.

## 0.37.0 - 2026-12-29

### Added
- **Search that goes to the message.** The search finds words in all chats, in any language, and shows the line with them. A click opens the chat right there, also when that was thousands of messages ago. It also finds lines in the memory of your projects.
- **Ctrl+F in a chat.** All places are marked. Enter goes to the earlier one, Shift+Enter to the later one, and a section with steps opens by itself.
- **Long, quiet chats of Claude Code get shorter** just before the cheap hour of the provider is over, from 200,000 tokens on. Your next message then does not pay for reading all of it again. A line in the chat says so, and another tells after your next message how many tokens that one read less. The chat itself stays, and rules and decisions are told again. It can be switched off in the settings under Agents.

### Changed
- **Agents that nobody uses for over an hour are ended**, which gives back 80 to 500 MB of memory for each one. Only Claude Code and Codex, and never one that works, asks, has helpers or programs running, or has messages waiting. It starts again when you begin to write, with the same chat.
- Saving no longer waits for the disk, and searching no longer stops the window. If Vriksh ends in the middle, nothing is lost.
- The small turning signs look the same and need far less work from the PC while agents work.

### Fixed
- A light model may write a name such as `<local-ping>` before it does something. It is no longer shown.
- A command that Codex left running was shown as failed when the turn was over, and a second time when it ended.

## 0.36.2 - 2026-12-29

### Fixed
- What you send is in view at once. After you opened a section or scrolled up, the chat stayed where it was, and your own message was below.
- Words of the chat no longer shine through below the message box.

## 0.36.1 - 2026-12-29

### Fixed
- What a failed command of Codex said had signs in it that are meant for a terminal.
- After going back with the files, or **Undo**, the project's memory still listed the undone work as done, if no open task stood for it.
- When an agent changed files within a moment after your message, the project's memory could miss it.
- A light model may repeat the name of the chat at the start of a later reply, such as `<rose-edit>`. It is no longer shown.
- The answer of a helper of Claude Code had words around it that are only for the agent.

## 0.36.0 - 2026-12-29

### Added
- **What a command says while it runs.** Open the section with the steps, and below a running command are its last lines. When it is over you see whether it worked and the end of what it said. Passwords and keys stay hidden there too.
- **What the helpers of an agent do.** Claude Code, Codex and others start helpers for a part of the work. Below each one you now see what it does right now, and after a click all of its steps and its answer.
- **Go back to here,** above your own messages. Your message comes back into the box and the chat goes on from there, with or without the files: what agents changed since is taken back, and the project's memory follows. It needs no Git.
  Nothing is lost: what came later is kept as a chat of its own, where the files can be put back.
- **Branch from here,** below each reply. A new chat begins with all that was said up to there, and any agent can go on with it. The first chat stays as it is.
- **Go on when the limit starts anew.** At a limit, Vriksh shows the time and goes on by itself then, if you want. You can take that back. It never changes to another account or agent by itself.
- **Unread chats** have a dot in the list and in their tab when their agent was done while you were somewhere else. Right-click a chat to mark it yourself.
- **Put away** chats that you are done with, by right-click. They stand below the others in a closed list, the search still finds them, and they come back when you write in them again.

### Fixed
- When another program, such as a virus scanner, held the notes of a project for a moment, new notes waited until the next task. Vriksh now tries again at once.

## 0.35.0 - 2026-12-29

### Added
- **Call a skill with /** in every agent. Type **/** at the start of a message for a list of all skills and commands, go on typing to narrow it, and press **Tab** to complete the name.
  The arrows, **Enter** and the mouse work too, and **Esc** closes the list. It is the same in Codex, which has another sign for skills of its own.
- **Save as skill** below a reply and above your own message. The agent turns your message into a skill that you can use again, you check its name, when to use it and what it does, and save it.
  **Use my exact words** does it without the agent. From then on **/** and the name are enough, or a short sentence that means the same.
- A skill can be on **everywhere**, for all projects and agents. A single project or chat can still leave it out.
- Skills can be changed in **Settings > Tools > Skills**.
- A skill that is off in a chat is switched on there when you call it with its name.

### Fixed
- **Tab** in the list of agents after an **@** moved the keyboard out of the message box.

## 0.34.1 - 2026-12-29

### Added
- **Add a provider** stands below OpenCode in **Settings > Agents** and in the **Accounts** menu. Before, only **Sign out** was there.

### Fixed
- After a sign-in or a new key, chats that were open kept the old list of models. Now they get the new one by themselves, and a chat that is working gets it after its answer.

## 0.34.0 - 2026-12-28

### Added
- **Git beside the chat.** See which files changed since the last save and their lines, tick what belongs together, write one sentence, and save or send it. **Put aside** clears the project for a
  moment and loses nothing. Vriksh warns before a file goes in that looks like it holds a key. It uses the Git of your PC with its own sign-in.
- **A terminal beside the chat,** in the folder of the project. **Ctrl+`** opens it. **Give to the agent** puts what it shows into your draft. It asks before it takes several pasted lines.
- **Free models,** in **Settings > Free models**: which services have some, their limits, and whether they learn from what you send. OpenCode asks for the key in its own window.
- **Models on your own PC** with Ollama: see which one fits your graphics card, get it with one click, and switch it on for OpenCode.
- Free models have the word **Free** in the list of models. A long list has a search, and can show only the free ones.

### Fixed
- In a very large project, or on a busy PC, the notes of a task could be left out of the memory when Vriksh could not look at all files in time. Now the word of the agent counts then.

## 0.33.0 - 2026-12-28

### Added
- **Call an agent with @.** Write **@** in a message and pick an agent. The present one asks it for help, and you are not asked again, because you named it yourself.
- **What an agent is doing** stands at the end of the chat while it works, also when it made no to-do list.
- **"Continue" after a break** is enough. After three hours the agent gets the open tasks of the chat along with your message.
- **Servers that you set up in one agent** can be taken over for all agents, in **Settings > Tools**. Keys are not read, so you type each one once.
- **Tools that only read** work while an agent plans or may only look. Vriksh asks before each use.
- **A skill that fits your message** and is off in the chat is named above the message box.
- **More files:** LibreOffice, RTF, notebooks, Word, Excel and PowerPoint from before 2007, TIFF, BMP and SVG.
- The agent can choose from drop-down lists on web pages.

### Changed
- **The memory finds more.** Notes that were moved to the older files are found again, and fitting notes come with later messages too, not only at the start. A new chat starts with fewer old errors, so it uses less.
- After a turn that was cut off, the next agent is asked for the notes that are missing.

### Fixed
- Notes and facts that an agent wrote in a damaged form are repaired instead of lost.
- News from another chat counts as told only when the agent has answered.
- A server on the web that has forgotten the connection is greeted again, and the use goes on.
- A recording that is still being written down reaches its own chat when you switch to another one.
- Models that OpenCode sorts into groups are offered and can be chosen.

## 0.32.2 - 2026-12-28

### Changed
- **The memory follows when you undo files.** `project.md` and `context.md` no longer tell of work that you took back: with one file, the lines that name it, and with all files, all that the task noted
  about its work. **Put back** brings the lines back. What you decided or wished stays, and so do errors and the log. A line that was changed since stays as it is. The chat shows what went out.

## 0.32.1 - 2026-12-28

### Fixed
- Codex with a light model could show its notes for Vriksh, or the name of the chat, as part of its reply. Both are hidden and used now, also in the forms that it wrote them in.
- When you take only some files of an agent that worked in a copy, `project.md` and `context.md` no longer say what it did in the others. That waits until you take them.
- The line around a column stays whole at the bottom.

## 0.32.0 - 2026-12-28

### Added
- **Several agents on one job,** in the menu of the plus. Up to four agents stand side by side and get the same task, or each one of its own. You see how each stands, what it has used and how full its
  limit is. You can write to all of them, to one, or stop all. Chats with one agent stay as they are.
- **Each works in its own copy of the project,** so it need not ask for every file. Nothing in your project changes before you take it.
- **Compare what they made,** file by file, and choose whose version you want. If your project has another version of a file meanwhile, Vriksh says so and never chooses for you. What you took stands in
  the chat with an **Undo**.
- **Notes of an agent** reach `project.md` only when you have taken files from it. Only one agent of a job uses the browser at a time.

## 0.31.0 - 2026-12-28

### Added
- **An installer,** `Vriksh-Setup.exe`. It needs no administrator, and puts Vriksh in the start menu. The zip stays. Your chats and settings are the same with both, and stay
  when Vriksh is removed.
- **Extra tools with one click each,** in **Settings > Extras**: the search in documents, the code map and the browser tool with Node.js. No Python and no scripts are needed any more. The
  exact dictation for NVIDIA cards is one click too, in **Settings > Dictation**. Each file is checked before it is used.
- **A new version of an agent is tried first.** Vriksh lets it talk to a stand-in on your PC, and sees whether it asks before it changes a file, keeps to a no and goes on after a yes. This
  uses none of your limits. With a version that fails you can still chat, but it changes nothing. You can use it anyway, or go back to the tested one. **Settings > Agents** can look for newer versions.
- **Find servers for your agents** in the official list of MCP servers, in **Settings > Tools**. You see who published one, what it would run and what it needs before anything is loaded.
- **Find skills** from Anthropic, OpenAI or any open place at GitHub. You see the whole text, the licence, the scripts, and whether it would skip questions, before you add it. The skills and servers
  inside a plugin can be added for all agents in the same way.
- **Sign in at a server** in your own browser. The sign-in is kept in the Credential Manager of Windows, is renewed by itself, and no agent gets it.

### Changed
- **The same three words for every agent:** **Ask first**, **Edit freely** and **No checks**. They do what the modes with other names did before. What only one agent has, such as **Plan**, stands below them.
  Codex has a real **Ask first** now, in which it can also use your added tools. Its **Read only** stays.

## 0.30.0 - 2026-12-28

### Added
- **Word, Excel, PowerPoint, e-books and photos of iPhones** can be added to a message. The agent gets the text, or a picture that it can open. Large files can be searched
  by meaning. A process of its own reads each file, so a damaged one cannot take the window down.
- **Formulas, diagrams and pictures in replies.** Formulas are drawn where they stand, and Mermaid diagrams can be switched to their text. A picture of your project is
  shown. A picture from the internet says where it is and loads only when you click. **Copy** still gives the original text.
- **Dictation without an NVIDIA card.** Settings > Dictation gets it after one click, about 70 MB, and it runs on your processor. You choose between **Quick** and **Exact**, and see
  how long your last text took. With an NVIDIA card it goes on as it was set up.
- **Words while you speak,** above the message box. When you are done, the text goes into the message as before. You can also choose your language.
- **A light window.** Settings > Look has **Dark**, **Light** and **Like Windows**. Dark looks as it did.
- **Size and letters.** Everything from 80 to 160 percent, also with Ctrl and + or -, and other fonts for text and code. Both are kept.
- **Save a chat as a file,** with a right click on it: a page for any browser, which can also be printed, or Markdown.

### Fixed
- **Dictation said "No speech detected"** after every recording, also with an NVIDIA card. Whisper understood the words and did not hand them over.
- **Notes for the project memory were sometimes shown in a reply** and not saved, when a light model wrote them in another form.

## 0.29.0 - 2026-12-28

### Added
- **An agent that comes back goes on with its own chat,** and gets only what came since: the messages, the changed files and the new rules. It does so only when that costs
  fewer tokens than a new start. A click on the line about the handover shows both costs, and there you can choose the other way.
- **Change the handover before it goes.** Open the line, write in it, and see the size as you type. Your version is used once, and the chat itself stays as it is.
- **Agents can look into the other chats of the project** when something from before is needed. They never see chats of other projects, side chats, or a chat that you deleted.
- **Decisions and open points,** with a right click on a chat: what you decided, what you turned down and what is still open. A click on a line goes to the message that it
  came from. A line that stands in no message is not kept, and each line can be removed. It comes from the notes that agents write anyway, so it uses no more tokens.

## 0.28.0 - 2026-12-28

### Added
- **Close the window and the agents work on.** Vriksh asks once. It is then an icon beside the clock that says how many chats work. A click opens the window
  again, and a right click lets you quit. With no agent at work, closing ends Vriksh as before.
- **Notices of Windows** when a chat that you are not looking at is done, could not finish or has a question. A click opens that chat. They say only which agent
  it is. The words of the chat are in them only if you turn that on.
- **The PC stays awake while an agent works,** and only then. The screen may turn off. A chat that waits for your answer lets the PC sleep.
- **Settings > Background** has a choice for each of these.

### Changed
- **A second start opens the window that is there,** in place of a second one on the same chats. A start in the middle of an update waits until that is done.

## 0.27.0 - 2026-12-28

### Added
- **Write while an agent works.** Enter puts your message in line above the message box, and it is sent when the agent is done. **Send now**, or Ctrl+Enter,
  gives it to Claude Code and Codex at once: they read it before their next step and go on. Each waiting message can be changed or taken out. After a stop, an
  error or a limit the messages stay there on hold until you send them. The side chat can do the same.
- **What you typed is still there after a restart,** also after a crash: the message box with its pictures, a message you were changing, messages that wait,
  and the side chat. A new chat in which you only typed is kept too, under your first words.
- **One message that cannot be drawn** is shown as plain words. The rest of the chat and the window go on.

### Fixed
- The side chat sometimes never answered its first question, when it was asked before Claude Code had told its models.
- Claude Code answers the first message sooner. It waited for every connection of its plugins, up to half a minute when one could not be reached.

## 0.26.0 - 2026-12-27

### Added
- **See what an agent changed.** Below a reply stands, for example, "3 files changed +12 −4". A click lists the files, and a click on a file shows the
  lines that came and went. It works the same for every agent, and also finds what a command changed.
- **Undo** for one file or for the whole reply, and **Put back** to take the undo back. When a file was changed again after the reply, Vriksh asks first. The
  agent learns with your next message what you undid.
- **Settings > Files** shows how much room the copies for this take, deletes them, or turns it off. The copies stay on this PC for 30 days.
  Files above 10 MB, files that hold keys and what Git ignores are not copied, so they cannot be undone.

## 0.25.0 - 2026-12-27

### Added
- **New versions come by themselves.** Vriksh asks GitHub when it starts and once a day. When there is a newer version, a line offers it: **Get it**, then
  **Restart**. Only the exact file that was published is used, and nothing is loaded without a click. It can be switched off in **Settings > About**.
- **A working style** in **Settings > Agents**: short answers and small changes, or the agent's own way. New users begin with the agent's own way. Whoever
  used Vriksh before keeps the short style.
- An open source license (MIT), a [privacy page](PRIVACY.md) and a [code signing policy](docs/code-signing.md). They are also linked in **Settings > About**.

### Changed
- The README says more exactly what the browser asks about, what leaves the PC, and that Vriksh is independent of the makers of the agents.

## 0.23.0 - 2026-12-27

### Changed
- When an agent stops in the middle of a reply, for example at its limit, the next agent gets everything it said and did in that reply. Before, that was
  only the last bit. It also works when several agents in a row reach their limits, and after a restart. Above about 17,000 tokens the oldest texts are
  left out, and the next agent is told which ones and how to read them.
- The chat says when a reply could not be finished.
- A new chat with Claude Code starts with about 3,700 tokens less. Four of its own tools that have no use in Vriksh are left out. Claude Code outside Vriksh is
  not changed.

## 0.22.0 - 2026-12-27

### Added
- **A side chat** at the right of each chat, for questions while the main chat stays as it is. It is opened with the bubble in the title bar. It
  knows what the main chat is about, how far the agent is and what it did, also while the agent works. It can only read. It gets a short
  status with your question and looks up the rest, so a question costs little. It begins with the light model of the same agent, and you can choose another.
- **Ask about a part.** Select something in an answer, and **Ask about this** takes it to the side chat. **Quote in message** puts it into the
  main message box.
- **A to-do list in long tasks.** It stands at the end of the chat and shows what is done, what the agent does now and what is left. Short questions get none.

### Changed
- **The browser** opens in the panel at the right, small and large. The main chat stays usable next to it.

## 0.21.0 - 2026-12-27

### Added
- **Open chats stay up to date.** A rule or decision from one chat, or a change you make in `project.md` or `about-me.md`, reaches the other open chats
  with their next message. Only the lines that changed are sent, and only once.
- When an agent shortens a long conversation, it gets your rules again with the next message.
- After a switch, **Hands over about … tokens** shows how much the new agent gets. A click shows all of it.
- An agent that is asked for help gets your rules and restrictions for the project.

### Changed
- The mode "Ask" of Codex is now called **Edits project files**, because it changes files in the project without asking. When you switch from an agent that asks
  first, the chat says so.
- When an old and a new decision disagree, agents know that the later one counts.
- **Keep out of Vriksh's memory** works both ways: agents of that project no longer look up your other projects and standalone chats.
- A chat from before this version gets the rules of its project once more.

### Fixed
- Turning off **Search in this project** ends the reading at once, also while many small files are read.

## 0.20.0 - 2026-12-27

### Added
- **Tabs at the top.** Open chats stand as tabs in the title bar, each with its agent, how it stands and a cross. A middle click closes one too.
  If there are many, the mouse wheel moves them. The column at the right is still there: Settings, Look, **Tabs**.
- **Short names.** The agent names a chat in one to three words with the beginning of its first answer. That takes no request of its own.
- **Ctrl+Tab** goes to the next tab, and Ctrl+Shift+Tab to the one before, but not while you type or speak. It can be turned off in the settings.

### Changed
- The list of projects, and the chats of each project, slide out from under their line and back.

## 0.19.0 - 2026-12-27

### Added
- **Settings** opens a whole page instead of a small menu. Its sections stand at the left: Look, Agents, Memory, Tools, Dictation, Browser and
  About. Memory and Tools are pages there now, not boxes. What you typed and did not save stays, and is marked **Not saved**.
- The settings say when an agent waits for an answer. A click leads to its chat.
- Vriksh warns before it sends a message when `project.md`, `context.md` or `about-me.md` cannot be read. The agent is told too.
- When a turn is cut off, or its notes are damaged, the next message asks the agent for the notes once.

### Fixed
- One damaged letter or file no longer hides your other rules from the agents. Files that Notepad saved as ANSI or UTF-16 are read too, and
  Vriksh never writes to them until they are saved as UTF-8.
- In a standalone chat, finishing one task no longer removes other tasks that begin with the same words.
- A search in the memory finds the right note, also when the title of another chat fits a little.
- A reply is saved every two seconds while it arrives. After a crash or a power cut it is still there, marked as interrupted. Closing a chat
  or Vriksh in the middle of a reply keeps the text too.
- Notes that an agent wrote before you pressed Stop, or before it failed, are kept.
- A damaged notes block is never shown in the chat.
- A release is only made when all tests pass, and the tests never touch a real account folder.

### Changed
- Before a standalone chat is deleted, Vriksh says that the files and pictures in its own folder stay on this PC.

## 0.18.3 - 2026-12-26

### Fixed
- **Move old text to context.md** also took rules out of `project.md`, where every agent sees them. With your next message, the agent now
  puts the rules, decisions and open tasks of the moved text back as short lines. It is asked until it says that this is done.

## 0.18.2 - 2026-12-26

### Added
- **New chat** and **New tab** start a standalone chat. Use the plus on a project to start a chat in that project.
- Standalone chats keep short notes and an index in `.vriksh/standalone`. Any chat can look up those notes when you ask about an earlier conversation.

## 0.18.1 - 2026-12-26

### Added
- The message about an update has a **Restart** button. Vriksh closes and opens again with the new version. It asks first when an agent is
  working or when something you typed was not sent.

### Fixed
- After the long text of `project.md` was moved, the other open chats of the project still said that the page is long.

## 0.18.0 - 2026-12-26

### Added
- **The next agent gets all of `project.md`.** It has new sections: objective, instructions, restrictions, decisions, corrections, rejected
  approaches, tasks, errors, what you liked, and key facts. Each chat has a part of its own there, and an agent gets only that of its chat.
- **`context.md`** holds what is not needed each time: how things work, changes, what worked, finished tasks and the log. An agent gets the
  parts that fit your message. An old `project.md` is rearranged with the next note, and no line is lost.
- When long text in `project.md` is not from Vriksh, one button moves it to `context.md`, word for word. It can be undone.
- The end of what a command said is kept on this PC, so that the next agent can look up a test result.
- Agents follow the rules of [Ponytail](https://github.com/DietrichGebert/ponytail) for small and complete changes, answer in few words, and sum up
  a long answer in one line.

### Changed
- After a switch the agent gets the first two and the last two of your messages whole, the newest answer whole, and one line for each message
  between. It was cut to about 1,500 tokens before.
- Agents can read a long earlier message to its end, and the search finds the right place in it.

### Fixed
- A line of `project.md` that was too long was shortened for good. All of it is now in `context.md`.

## 0.17.1 - 2026-12-25

### Changed
- Vriksh runs on other PCs without the Visual C++ package from Microsoft.
- The agents have letters instead of the logos of their makers. A build of your own can use the logos.
- When dictation, the search or a graphics driver is missing, Vriksh says what is needed and where it comes from.

### Fixed
- One line too many in the **•••** menu.

## 0.17.0 - 2026-12-25

### Added
- **Downloads** in the browser, for the agent and for you. Vriksh asks where a file goes, shows how far it is, and then where it is.
- **Tabs** in the large view of the browser. You can look at any tab while the agent works in another.
- A PDF that is open in the browser can be saved.

### Changed
- Every agent can use the browser by itself. The switch "Browser in this chat" is gone, and sites on the internet open without a question.
  What cannot be taken back is still asked about, such as buying, sending or deleting.
- The large picture of the browser is sharp: one pixel of the page on one pixel of your screen.
- Sign-ins in the browser stay until the site ends them, also when Vriksh is closed.
- The browser costs an agent about 300 tokens in a message instead of 1,000.

### Security
- Private notes such as `project.md` stay out of Git by themselves. If Git keeps them already, Vriksh tells you.

## 0.16.0 - 2026-12-25

### Added
- **Key facts** in `project.md`: the goal, links, results and choices, which other saves cannot overwrite.
- Each chat has its own line under "Current state".
- An agent that takes over a chat can look up its older messages.
- New versions go in by themselves the next time Vriksh starts. If a new one does not start, the one before comes back.

### Changed
- Handing a chat to another agent is shorter: your messages, the final answers, the changed files and what failed, in at most about 1,500 tokens.
- A new chat in a Codex account is named after what you wrote, not after the text that Vriksh adds.
- Notes are fewer and shorter, and a changed recipe replaces the old one.
- When you state a lasting wish, the agent is reminded to save it.

### Security
- What looks like a password or key is hidden in the steps of an agent. It cannot find all of them.

### Fixed
- Normal sentences with words such as "token is" are no longer taken for a password.

## 0.15.0 - 2026-12-25

### Added
- "Saved to project.md" and "Saved to memory" open to show the exact lines and the reason, both with Undo.
- Vriksh asks before it adds to a `project.md` that it did not make.
- "Remember this about me" works for plain facts too, and always asks first.

### Changed
- The commands of an agent are in one closed section, "Running commands".
- A plain question saves nothing. Notes are kept only when files changed, or something was decided, learned or asked for.
- Claude Code's own memory is off inside Vriksh, so there is one place for what is remembered.

## 0.14.0 - 2026-12-25

### Changed
- The usage circle has 20 dots of 5% each, which fill bit by bit. The color moves from blue over yellow at 70% to red at 90%.
- The name beside the logo is wide and bold.

## 0.13.0 - 2026-12-25

### Added
- A usage circle beside the model, with a box for each limit and the tokens of the chat.
- Point at a chat on the left for its full name and the day it was last used.
- Scrolling with the middle mouse button.
- **Esc** cancels a voice recording.

### Changed
- New icon: a white tree on a black rounded square. The name beside the logo is in capitals.
- Models and efforts are listed by their real names only, without "Usual".
- The microphone and plus buttons are animated.
- No dates under Recents.
- `Vriksh.exe` is in the main folder of the project. The biggest source files are split by subject.

## 0.12.0 - 2026-12-25

### Added
- **Settings > Tools**: add an MCP server or a skill once and use it with every agent, for one chat or a whole project.
- Vriksh shows the whole command before a server's first run, and asks before each use of a tool.
- Keys for these servers are kept by Windows Credential Manager.
- Steps to set up Blender.
- A list of the plugins that each agent has.

## 0.11.0 - 2026-12-25

### Added
- **Grok Build**, formerly Cursor, as an agent.
- One browser for all agents, with a live picture and **Take over** for signing in.
- A memory for all projects in the `.vriksh` folder: a page about you, a list of your projects, and what worked.

### Fixed
- A chat whose messages cannot be read is never deleted when it is closed.
- A file that is in the way of a folder is named in plain words.

## 0.10.0 - 2026-12-25

### Added
- **Projects** in the sidebar, with a name, several folders, a primary folder, pins and their own chats.
- Copy, like and dislike below each reply. Copy or edit your own messages.
- One button that sends and stops.

### Changed
- An agent gets a short start instead of reading all of `project.md`, which saves tokens.

### Fixed
- Replies start on the same line.

## 0.9.0 - 2026-12-25

### Changed
- **CombiAgent is now Vriksh**: Versatile Runtime Integrating Knowledge, Skills & History. Chats and accounts move over by themselves.
- New tree logo and icon.

### Fixed
- A Codex chat that could not be continued starts again by itself.
- Notes that Windows blocked are saved when you come back to the window.

## 0.8.0 - 2026-12-24

### Added
- **Add agent**: find or install an agent, sign in and name it. Any number of accounts.
- Agents can be renamed, moved and removed. Two entries with the same account are marked.
- A first start with no agents connected.
- A build switch that shows letters instead of the agents' logos, for a public version.

### Fixed
- A chat without a project folder writes nothing where the app was started.

## 0.7.0 - 2026-12-24

### Added
- An **Accounts** menu.
- Warnings can be closed.

### Changed
- Every button and row is lined up, and the pill shapes are gone.

### Fixed
- The status of a chat is no longer cut off.
- The question before a sign-out says what else it affects.

## 0.6.0 - 2026-12-24

### Added
- Voice dictation that runs on your PC.
- Change the agent in the middle of a chat.
- Search in past chats.

### Changed
- New window: past chats on the left, active chats on the right, and a simpler message box.

### Fixed
- "Try again", slash commands and the setting for calls between agents work after a change of agent.
- The microphone stops by itself when the window is not drawn.

## 0.5.0 - 2026-12-24

### Changed
- Dark glass look over the blurred desktop picture, with a strength setting.

### Fixed
- Missing, plain and changing desktop pictures.
- Agents no longer follow a Windows setting that sends them to another server. That made Claude chats hang.
- A silent agent says what it waits for.

## 0.4.0 - 2026-12-24

### Added
- A newer Claude Code kept for this app only, with Opus 5.6 and Sonnet 5.6.
- Claude Code's own skills are listed.

## 0.3.0 - 2026-12-24

### Added
- Search in a project's documents and code, off until you turn it on.

### Changed
- Models are shown with their real numbers.
- Signing in is easier.

### Fixed
- Notes are kept when Windows blocks a folder, with a clear message.

## 0.2.0 - 2026-12-24

### Added
- **Recipes**: how a result you liked was made is saved, with Undo.
- Agents can ask each other for help. You are asked first.

## 0.1.0 - 2026-12-24

The first version.

### Added
- Claude Code, Codex with three separate accounts, and OpenCode in one window, each chat with its own agent, model and effort.
- Several chats can work at the same time.
- Questions for approval, pasted pictures and saved chats.
- `project.md`, the memory that all agents of a project share.
- Codex runs in a sandbox that needs no administrator prompt.
