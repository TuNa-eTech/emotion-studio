use super::*;
use std::{io::Read, thread};

struct Byte<R>(R);
impl<R: Read> Read for Byte<R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(&mut b[..1])
    }
}
struct Block(mpsc::Receiver<()>);
impl Read for Block {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        let _ = self.0.recv();
        Ok(0)
    }
}

#[test]
fn byte_stream_crlf_comments_unknown_and_bad_end() {
    let run = Run::native(
        || {},
        |link| {
            let stop = Stop {
                now: Instant::now,
                link,
                deadline: Instant::now() + Duration::from_secs(5),
            };
            let done = serde_json::to_string(&answer(vec![])).unwrap();
            for sep in ["\n", "\r\n"] {
                let body=format!(": ping\n\nevent: other\ndata: ?\n\nevent: text\ndata: {{\ndata: \"text\":\"Chào\"}}\n\nevent: done\ndata: {done}\n\n").replace('\n',sep);
                let mut pieces = vec![];
                let a = wire::listen(
                    Byte(std::io::Cursor::new(body)),
                    &stop,
                    Duration::from_secs(1),
                    |p| pieces.push(p),
                )
                .unwrap();
                assert_eq!(a.finish, Finish::Stop);
                assert_eq!(
                    pieces,
                    [Piece::Text {
                        text: "Chào".into()
                    }]
                );
            }
            for body in [
                "",
                ": ping\n\n",
                "event: done\ndata: {}\n\n",
                "event: done\ndata: x\n\n",
            ] {
                assert!(matches!(
                    wire::listen(body.as_bytes(), &stop, Duration::from_secs(1), |_| {}),
                    Err(Trouble::Lost)
                ));
            }
            let (_tx, rx) = mpsc::channel();
            assert!(matches!(
                wire::listen(Block(rx), &stop, Duration::from_millis(20), |_| {}),
                Err(Trouble::Lost)
            ));
            Ok(())
        },
    );
    wait_ok(run);
}
pub(super) fn wait_ok(run: Run) {
    let start = Instant::now();
    loop {
        for e in run.events() {
            if let Event::Ended(result) = e {
                result.unwrap();
                return;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn stop_interrupts_a_blocked_stream() {
    let (ready, rx) = mpsc::channel();
    let (result, done) = mpsc::channel();
    let run = Run::native(
        || {},
        move |link| {
            let stop = Stop {
                link,
                deadline: Instant::now() + Duration::from_secs(60),
                now: Instant::now,
            };
            let (_sender, blocked) = mpsc::channel();
            ready.send(()).unwrap();
            result
                .send(matches!(
                    wire::listen(Block(blocked), &stop, Duration::from_secs(30), |_| {}),
                    Err(Trouble::Stopped)
                ))
                .unwrap();
            Ok(())
        },
    );
    rx.recv_timeout(Duration::from_secs(1)).unwrap();
    run.stop();
    assert!(done.recv_timeout(Duration::from_secs(1)).unwrap());
    run.finish();
    assert_eq!(
        run.events().last(),
        Some(Event::Ended(Err(Failure::Stopped)))
    );
}

#[test]
fn unknown_stream_error_keeps_billing_and_only_retries_when_free() {
    for billed in [true, false] {
        let (sender, receiver) = mpsc::channel();
        let run = Run::native(
            || {},
            move |link| {
                let stop = Stop {
                    link,
                    now: Instant::now,
                    deadline: Instant::now() + Duration::from_secs(5),
                };
                let error = json!({"error":{"code":"new_provider_problem","message":"unknown"},"billed":billed,"turn":turn()});
                let stream = format!("event: error\ndata: {error}\n\n");
                let problem = wire::listen(
                    std::io::Cursor::new(stream),
                    &stop,
                    Duration::from_secs(1),
                    |_| {},
                )
                .unwrap_err();
                sender.send(problem).unwrap();
                Ok(())
            },
        );
        wait_ok(run);
        let problem = receiver.recv().unwrap();
        assert!(matches!(&problem,Trouble::Stream(error) if error.error.code==Code::Unknown));
        assert_eq!(problem.may_be_billed(), billed);
        let case = Case::new(sample(1));
        let report = case.play(
            Script {
                replies: [Err(problem)].into(),
                ..Default::default()
            },
            case.request(),
        );
        assert_eq!(report.log.keys.len(), if billed { 1 } else { 2 });
        if !billed {
            assert_ne!(report.log.keys[0], report.log.keys[1]);
        }
        assert_eq!(report.log.lookups, 0);
    }
}

#[test]
fn debug_never_includes_conversation_content() {
    let call = Call {
        messages: vec![json!({"content":"private"})],
        tools: vec![],
        tool_choice: Choice::None,
    };
    let mut response = answer(vec![]);
    response.message["content"] = "private".into();
    let piece = Piece::Text {
        text: "private".into(),
    };
    let refusal: Refusal = serde_json::from_value(
        json!({"error":{"code":"bad_request","message":"private","details":"private"}}),
    )
    .unwrap();
    assert!(!format!("{call:?} {response:?} {piece:?} {refusal:?}").contains("private"));
}
