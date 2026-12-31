use vriksh_core::agent::AgentKind;
use vriksh_core::forks::Mark;
use vriksh_core::own_chats::OwnChat;
use vriksh_core::points::PointKind;
use vriksh_core::store::{Chat, Role, Store};

fn chat(store: &Store, title: &str) -> Chat {
    let mut chat = Chat {
        id: 0, title: title.into(), project: "/garden".into(), agent: AgentKind::Codex, account: "codex-1".into(),
        model: None, effort: None, mode: "ask".into(), conversation: Some("thread".into()), open: true,
    };
    chat.id = store.add_chat(&chat).unwrap();
    chat
}

fn say(store: &Store, chat: &Chat, role: Role, text: &str) -> i64 {
    store.add_message(chat.id, role, text, &["a.png".to_owned()]).unwrap()
}

fn texts(store: &Store, chat: i64) -> Vec<String> {
    store.messages(chat, None, 100).unwrap().into_iter().map(|m| m.text).collect()
}

/// Two turns, with something of everything that belongs to a message.
fn garden() -> (Store, Chat, Vec<i64>) {
    let store = Store::in_memory().unwrap();
    store.add_first_five().unwrap();
    let main = chat(&store, "Roses");
    let mut ids = Vec::new();
    for turn in ["one", "two"] {
        ids.push(say(&store, &main, Role::User, &format!("ask {turn}")));
        ids.push(say(&store, &main, Role::Tool, &format!("step {turn}")));
        // Another chat goes on at the same time.
        say(&store, &chat(&store, "Other"), Role::User, "elsewhere");
        ids.push(say(&store, &main, Role::Agent, &format!("reply {turn}")));
    }
    for turn in [0, 3] {
        store.set_liked(ids[turn + 2], Some(true)).unwrap();
        store.step_failed(ids[turn + 1]).unwrap();
        store.set_output(ids[turn + 1], "said").unwrap();
        store.set_helper_steps(ids[turn + 1], "{}").unwrap();
        store.set_added(ids[turn]).unwrap();
        store.add_point(main.id, PointKind::Decided, "Red", ids[turn + 2]).unwrap();
    }
    store.set_calls(main.id, "auto").unwrap();
    (store, main, ids)
}

#[test]
fn a_branch_has_all_up_to_its_reply_and_leaves_the_chat_alone() {
    let (store, main, ids) = garden();
    let sent = vec![("Project".to_owned(), "Grow roses".to_owned())];
    store.set_sent_memory(ids[2], &sent).unwrap();
    let new = store.branch(main.id, ids[2], &Chat { title: "Roses (branch)".into(), conversation: None, ..main.clone() }).unwrap();
    assert_eq!(texts(&store, new), ["ask one", "step one", "reply one"]);
    assert_eq!(texts(&store, main.id).len(), 6);
    let copied = store.messages(new, None, 100).unwrap();
    assert_eq!(store.sent_memory(new, 0, i64::MAX).unwrap()[&copied[2].id], sent);
    assert!(copied[2].liked == Some(true) && copied[0].images == ["a.png"] && copied[0].at > 0);
    assert_eq!((store.failed_steps(new).unwrap(), store.added(new).unwrap()), (vec![copied[1].id], vec![copied[0].id]));
    assert_eq!((store.output(copied[1].id).unwrap().as_deref(), store.helper_steps(copied[1].id).unwrap().as_deref()), (Some("said"), Some("{}")));
    let points = store.points(new).unwrap();
    assert_eq!((points.len(), points[0].message, store.points(main.id).unwrap().len()), (1, copied[2].id, 2));
    assert_eq!(store.calls(new).unwrap().as_deref(), Some("auto"));
    // What is said next comes after the copies.
    say(&store, &Chat { id: new, ..main.clone() }, Role::User, "more");
    assert_eq!(texts(&store, new).last().unwrap(), "more");
    // Once more, from the branch itself.
    let deeper = store.branch(new, copied[0].id, &main).unwrap();
    assert_eq!(texts(&store, deeper), ["ask one"]);
}

#[test]
fn going_back_moves_what_came_later_with_the_agents_conversation() {
    let (store, main, ids) = garden();
    let own = |conversation: &str, upto: i64| OwnChat { conversation: conversation.into(), folder: "/garden".into(), upto, ..OwnChat::default() };
    store.set_own_chat(main.id, "claude", &own("early", ids[2])).unwrap();
    store.set_own_chat(main.id, "opencode", &own("late", ids[5])).unwrap();
    // This one went on after it was written down.
    store.set_own_chat(main.id, "codex-1", &own("thread", ids[2])).unwrap();
    for account in ["claude", "opencode", "codex-1"] {
        store.set_size(main.id, account, 100).unwrap();
    }
    store.set_setting(&format!("told {}", main.id), "rules").unwrap();
    let later = store.go_back(main.id, ids[3], &Chat { title: "Later".into(), ..main.clone() }).unwrap();

    assert_eq!(texts(&store, main.id), ["ask one", "step one", "reply one"]);
    assert_eq!(texts(&store, later), ["ask one", "step one", "reply one", "ask two", "step two", "reply two"]);
    let moved = store.messages(later, None, 100).unwrap();
    assert_eq!(moved[3..].iter().map(|m| m.id).collect::<Vec<_>>(), ids[3..], "files and memory find them by their ids");
    assert_eq!((store.failed_steps(later).unwrap().len(), store.failed_steps(main.id).unwrap().len()), (2, 1));
    assert_eq!((store.points(later).unwrap().len(), store.points(main.id).unwrap().len()), (2, 1));
    assert_eq!(store.chat(main.id).unwrap().unwrap().conversation, None);
    assert_eq!(store.chat(later).unwrap().unwrap().conversation.as_deref(), Some("thread"));
    let known = |chat: i64, account: &str| store.own_chat(chat, account).unwrap().map(|own| (own.conversation, own.size.is_some()));
    assert_eq!(known(main.id, "claude"), Some(("early".into(), true)), "it knows nothing of what came later");
    assert_eq!((known(main.id, "opencode"), known(main.id, "codex-1")), (None, None));
    assert_eq!((known(later, "opencode"), known(later, "codex-1")), (Some(("late".into(), true)), Some(("thread".into(), true))));
    assert_eq!((store.setting(&format!("told {}", main.id)).unwrap(), store.setting(&format!("told {later}")).unwrap().as_deref()), (None, Some("rules")));
    assert!(store.marked(Mark::PutAway).unwrap().contains(&later));

    // Again, to the first message, and from a chat that was made this way.
    let all = store.go_back(later, ids[4], &main).unwrap();
    assert_eq!((texts(&store, later).len(), texts(&store, all).len()), (4, 6));
    let first = store.messages(main.id, None, 100).unwrap()[0].id;
    let whole = store.go_back(main.id, first, &main).unwrap();
    assert_eq!((texts(&store, main.id).len(), texts(&store, whole)), (0, vec!["ask one".to_owned(), "step one".into(), "reply one".into()]));
    say(&store, &main, Role::User, "anew");
    assert_eq!(texts(&store, main.id), ["anew"]);
    store.delete_chat(later).unwrap();
    assert_eq!(texts(&store, all).len(), 6);
}

#[test]
fn marks_are_kept_and_go_with_the_chat() {
    let store = Store::in_memory().unwrap();
    let one = chat(&store, "One").id;
    store.set_mark(one, Mark::Unread, true).unwrap();
    store.set_mark(one, Mark::Unread, true).unwrap();
    store.set_mark(99, Mark::Unread, true).unwrap();
    assert_eq!(store.marked(Mark::Unread).unwrap().into_iter().collect::<Vec<_>>(), [one]);
    assert!(store.marked(Mark::PutAway).unwrap().is_empty());
    store.set_mark(one, Mark::Unread, false).unwrap();
    store.set_mark(one, Mark::PutAway, true).unwrap();
    assert!(store.marked(Mark::Unread).unwrap().is_empty());
    store.delete_chat(one).unwrap();
    assert!(store.marked(Mark::PutAway).unwrap().is_empty());
}
