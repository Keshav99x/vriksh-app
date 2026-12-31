# Vriksh

**V**ersatile **R**untime **I**ntegrating **K**nowledge, **S**kills & **H**istory.

One Windows app for using Claude Code, Codex, OpenCode and Grok Build (formerly Cursor) side by side. It is written in Rust and runs
the official command-line programs with your own sign-ins.

![A chat asking for approval](docs/screenshots/look-approval.png)

## Get it

You need Windows 10 or 11 (64-bit) and an account for at least one of the agents. OpenCode also has free models without an account, and can use a model on your own PC.

1. Download **Vriksh-Setup.exe** from the [newest release](https://github.com/Keshav99x/vriksh-app/releases/latest) and open it. It needs no administrator. If you want no installation, take
   **Vriksh.zip**, unpack it where it can stay, such as `C:\`, and open `Vriksh.exe` in the folder.
2. Windows may say that it does not know the app, because it is new and [not signed yet](docs/code-signing.md). If you trust it, click **More info**, then **Run anyway**.
3. Click **Add agent** and pick one. Vriksh looks for it on your PC, or downloads it from its maker after you say yes.
4. Sign in. This happens on the agent's own page, and Vriksh never sees your password.
5. Choose a project folder and write a message.

![The first start](docs/screenshots/first-start.png)

**Good to know**

- This is an early version. Agents can change files and run commands. Vriksh asks first, so read the question before you click **Allow**.
- Your messages use the limits of your own accounts.
- The browser for agents needs Edge or Chrome. Vriksh gets the rest after a click.
- If Windows does not let Vriksh write in a folder such as Documents, allow `Vriksh.exe` in Windows Security > Virus & threat
  protection > Manage ransomware protection > Allow an app through Controlled folder access.

**Search and code map.** With **Search in this project** in the **•••** menu, agents find things in your PDFs and long texts by meaning, and get a map
of your code. Both run on your PC, without a graphics card. Get what they need with one click each in **Settings > Extras**. Nothing else has to be installed.

**Voice dictation** runs on your PC. Open **Settings > Dictation** and click **Get it** (about 70 MB). With an NVIDIA card there is a larger and more exact version, about 1.5 GB, on
the same page. Dictation without a card needs the [Visual C++ package](https://aka.ms/vs/17/release/vc_redist.x64.exe) of Microsoft, which most PCs have. Vriksh tells you if it is missing.

**A new version:** Vriksh tells you when there is one. Click **Get it**, then **Restart**. The file is checked, your chats are copied first, and the version before comes
back if the new one does not start. Up to version 0.23.0 this is not there yet: close Vriksh once and replace `Vriksh.exe` with the new one. Your chats stay.

**Where your data is:** on your PC only, in `%LOCALAPPDATA%\Vriksh` (also the copies of project files for undo), in `.vriksh` in your user folder, and in the notes of each project.
Vriksh has no server and collects nothing. What you write goes to the maker of the agent that you picked. It also asks GitHub for new versions, which you can switch off.
The [privacy page](PRIVACY.md) has the whole list. To remove Vriksh, use the Apps page of Windows, or delete `Vriksh.exe`. Your data stays until you delete these folders.

**From the zip to the installer:** close Vriksh and open `Vriksh-Setup.exe`. All chats, sign-ins and settings are there. If you once got extra tools with the scripts, the folder `tools` stays
in the old folder; get them again in **Settings > Extras**. Then you can delete the old folder.

## What it does

- Find past chats on the left, and open chats as tabs in the title bar. The agent gives each chat a short name with its first answer. Ctrl+Tab goes to the next tab and Ctrl+Shift+Tab to the one before.
- Press **Ctrl+K** to find a chat, a project, a setting, a skill or something to do. **Settings > Keyboard** lists all shortcuts, and each can be changed there.
- If you prefer the open chats in a column at the right, choose it under Settings, Look. Drag the edge of a sidebar to resize it, or use its title bar toggle to hide it. Right-click a chat to pin it.
- **New chat** and **New tab** start a standalone chat. To start a chat in a project, point at the project and click its new chat button.
- Make projects with the plus beside **Projects**. Give each one a name and choose the primary folder where agents work. Each chat has its own agent, model, effort and approval mode.
- Press **Shift+Enter** for a new line and **Enter** to send. The send button turns into Stop while an agent works.
- In an empty message box the up arrow brings back earlier messages. **Ctrl+S** puts a message aside and takes it back. Type **@** to name a file or an earlier chat. A very long paste becomes a file.
- Write on while an agent works. **Enter** puts the message in line until the agent is done, and **Ctrl+Enter** or **Send now** gives it to Claude Code or Codex at
  once. After a stop or a limit the messages wait for you. What you typed and did not send is still there after a restart.
- Close the window while an agent works and choose **Keep working**. Vriksh goes on as an icon beside the clock and tells you when a chat is done or has a question.
  **Settings > Background** has the choices.
- Choose how agents work in **Settings > Agents**: in their own way, or with short answers and the smallest change that does the job.
- The model and effort lists show real names. A new chat takes the ones you last chose for that agent.
- The ring beside the model shows how much of the limits is used. Click it for each limit, when it starts again, and the tokens of this chat.
  **Settings > Usage** shows the limits and tokens of all accounts together.
- **Settings** at the bottom left opens a page with everything you can set, sorted into sections: look, agents, memory, tools, dictation, browser and about. **Esc** leads back to the chats.
- Each account is kept apart, and shows who is signed in. The app never switches between accounts by itself.
- What an agent may do without asking is shown below the message box. Claude Code, OpenCode and Grok Build begin by asking before they change a file.
  Codex begins with **Edit freely**: it changes files in the project without asking, and asks before it goes outside it or online. With **Ask first** it asks before that too.
- Type **/** at the start of a message to call a skill, the same way with every agent. A list opens, it gets shorter while you type, and **Tab** completes the name.
- Did a message work well? Press **Save as skill** (the bookmark) below the reply. The agent makes a skill out of your message, and you check it before it is saved. Next time, **/** and its name are enough.
- Use **+** for files or slash commands. Pictures are saved in `pasted-images` in the chat's working folder. Other files are added to the draft by path.
- Add Word, Excel, PowerPoint, LibreOffice, RTF, PDF, notebook and e-book files, also those of Office from before 2007, and photos of an iPhone, scans (TIFF) and drawings (SVG). Vriksh gives the agent their text, or a picture that it can open.
- Formulas and Mermaid diagrams in replies are drawn. A picture from the internet loads only when you click it.
- **Settings > Look** has a light and a dark window, the size of everything (also **Ctrl** and **+** or **-**), and other letters.
  It also has colours, one of them with strong contrast, and a switch for less animations.
- The speaker below a reply reads it aloud with a voice of Windows, on your PC.
- Right-click a chat and choose **Save as a file** for a page that opens in any browser, or for Markdown.
- The microphone transcribes locally with Whisper, and shows the first words while you speak. You can also hold **Ctrl+D** while you speak. Press the checkmark to put the text into the draft, or × or **Esc** to discard it. Switching chats while you speak discards the recording. What is already being written down still goes to its own chat.
- Press the middle mouse button in a chat and move the pointer up or down to scroll. The farther, the faster.
- Point at a chat on the left for its full name and the day it was last used.
- Stop ends the agent and everything it started. The next message carries on the same chat.
- At a limit you can let the chat go on by itself when the limit starts anew. The PC has to be awake and Vriksh open.
- A dot shows a chat whose agent was done while you were somewhere else. Right-click a chat to put it away when you are done with it. The search still finds it.
- Switch agents below the message box, including at a limit. The chat keeps its history. The next message shares recent context with the agent you chose.
- Open the **side chat** with the bubble in the title bar, and ask about the main chat while its agent works: what it does, how far it is, or what a
  word means. Select a part of an answer and press **Ask about this**. The side chat only reads, and never disturbs the main one.
- Give one job to **several agents** (press **+**, then **Several agents on one job**). Up to four work side by side, each in its own copy of the project. **Compare** shows what each changed, and you choose
  file by file what comes into your project. You can undo it. Each agent uses its own limits, so four agents use about four times as much.
- **Git** and a **terminal** stand beside the chat, behind the bubble in the title bar or in the **•••** menu. In Git you see what changed since the last save, tick files, write one sentence, and save or send them.
  **Put aside** clears the project for a moment and loses nothing. The terminal works in the folder of the project, and **Give to the agent** puts what it shows into your draft. **Ctrl+`** opens it.
- **Settings > Free models** shows which services have free models, their limits, and whether they learn from what you send. It also gets a model for your own PC with [Ollama](https://ollama.com), and says
  which one fits your graphics card. Free models work through OpenCode and have the word **Free** beside them.
- Below each reply you see which files the agent changed. Click for the list and for the lines that came and went, and press **Undo** for one file or for all
  of them. **Put back** takes an undo back. The notes in `project.md` about these files go and come with them. It works for 30 days, without Git, and not for files above 10 MB, files that hold keys or what Git ignores.
  **Settings > Files** turns it off.
- Open the section with the steps to see what a command says while it runs, whether it worked, and what each helper of the agent does.
- Point at a message of yours and press **Go back to here** to go on from there, with the files as they were then or as they are now. What came later is kept in a chat of its own.
- Press **Branch from here** below a reply for a new chat that knows all up to there. Any agent can go on with it.
- In a long task the agent keeps a to-do list, and you see in the chat what is done and what is left. Without a list you see its last steps.
- Agents can ask each other for help. You are asked each time, or you set a chat to automatic. Write **@** and pick an agent to call it yourself.
- Like or dislike a reply, and the agent learns it with your next message. How a liked result was made is saved as a recipe.
- Point at your own message to copy it, or to change it and send it again.
- Turn on **Search in this project** in the title bar’s **•••** menu, and agents can search its PDFs, long texts and code on
  your PC.
- Every agent can use a browser by itself when a task needs a website, and you watch in a small live picture at the right of the chat. Click it to make it large there,
  look at any of its tabs, and press **Take over** to click and type yourself, for example to sign in. Sign-ins stay for the next time.
  When a file is downloaded, Vriksh asks where it goes. It is made to ask before something is bought, sent or deleted. It knows such buttons by their words and can miss one, so keep an eye on it when it matters. The browser is the Edge or
  Chrome of this PC with a profile of its own. Vriksh asks before it gets Playwright, and Node.js if you have none.
- Private notes such as `project.md` and `context.md` stay out of the Git repository of a project by themselves.
- Add MCP servers and skills once for all agents in **Settings > Tools**, and switch them on for a chat or a project. A skill can also be on everywhere. Vriksh shows the whole
  command before a server runs for the first time, asks before each use, and keeps keys in the Credential Manager of Windows. Servers that you set up in one agent before can be taken over for all. **Add Blender** has the steps for Blender.
- **Find a server** looks in the official list of MCP servers, and **Find skills** loads the skills of Anthropic, OpenAI or another place at GitHub, also those inside a plugin. You see what each one
  holds and does before you add it. At servers that want it you sign in with your own browser.
- The program of an agent in a new version is tried against a stand-in on your PC first. If it does not ask before it changes a file, you can only chat with it, unless you say otherwise.
- `project.md` in each project is kept up to date when something is worth saving, in labelled sections, and each new agent gets all
  of it but the parts of other chats. `context.md` holds the rest, and an agent gets what fits your message.
- Change the agent in the middle of a chat, and the new one gets your first and last messages, the newest answer, the open tasks,
  the changed files and what failed. It can look up the rest. After a break, "continue" is enough: the open tasks come along. **Hands over about … tokens** shows its size, and a click shows all of it.
  You can change it there for this one time.
- **An agent that comes back** to a chat goes on with its own conversation and gets only what is new, if that uses fewer tokens than a new start.
- **Decisions and open points** (right click on a chat) lists what was decided, refused and left open, and leads to the message. Agents can also look into the other chats of the same project.
- A rule or decision from one chat reaches the other open chats of the project with their next message, and only the lines that changed. When an
  agent shortens a long conversation, it gets the rules again. An agent that is asked for help gets your rules and restrictions too.
- What looks like a password or key in the steps of an agent is hidden. Not everything can be found, so still take care where you put keys.
- Vriksh also has a memory of all projects, in the folder `.vriksh` of your Windows user. `about-me.md` holds your rules for every
  project, and each new conversation gets it. Nothing goes in without your click. The other projects are only looked up when an agent
  needs them. What a task saved can be taken back with **Undo**. Open, edit or clear it all in **Settings > Memory**, and keep a project
  out of it in its settings.
- Standalone chats have their own short notes in `.vriksh/standalone`. `index.md` lists the chat names, dates and summaries.
  Any chat can use `recall` to look up those notes when you refer to an earlier conversation.

![The files that an agent changed](docs/screenshots/files-changed.png)

![Git beside the chat](docs/screenshots/git.png)

![Free models, and models on your own PC](docs/screenshots/free-models.png)

![The limits and the tokens of a chat](docs/screenshots/usage-box.png)

![Projects and the settings of one](docs/screenshots/projects-settings-wide-150.png)

![Models with their numbers](docs/screenshots/look-menu.png)

![The memory of all projects](docs/screenshots/memory-page-wide-150.png)

![Asked before something is remembered](docs/screenshots/memory-card-wide-150.png)

![Tools for all agents](docs/screenshots/tools-servers-wide-150.png)

![Asked before a tool is used](docs/screenshots/tools-call-wide-150.png)

![The browser of a chat](docs/screenshots/browser-small-wide.png)

![Taking over the browser](docs/screenshots/browser-taken-wide.png)

![Asked where a file goes](docs/screenshots/browser-file-asked-wide.png)

![One agent asks for another](docs/screenshots/calls.png)

![Search is on for this project](docs/screenshots/search.png)

![A key is hidden until you want to see it](docs/screenshots/key-hidden-150.png)

## What changed

Every version, back to the first one, is in the [changelog](CHANGELOG.md). It was called CombiAgent before 0.9.0.

## For developers

- Build it on Windows with [Rust](https://rustup.rs): `powershell -ExecutionPolicy Bypass -File scripts/build.ps1`. It puts `Vriksh.exe` in this folder.
  A later version waits in the folder `update`, and Vriksh offers a restart to take it.
- `scripts/get-claude.ps1` and `scripts/get-codex.ps1` get a fixed version of these agents for this app only.
- `cargo test --workspace` runs the tests. They use no agent limits. `vriksh-probe` and the `live_window` example talk to the real agents and use a little.
- The `Vriksh.exe` of a release is built by [GitHub](.github/workflows/release.yml) from the code of its tag.
- [Decisions and known pitfalls](docs/decisions.md) · [Connection test](docs/connection-test.md)

## License

Vriksh is open source under the [MIT license](LICENSE). The parts made by others are in [THIRD-PARTY.md](THIRD-PARTY.md), with their own licenses.

## Code signing policy

Releases are not signed yet. How they are built, who approves them and what will be signed is in the [code signing policy](docs/code-signing.md).

Vriksh is an independent project. It is not made, checked or supported by Anthropic, OpenAI, xAI, Anomaly or Microsoft. Their names belong to them.
