use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use super::{Instance, Request, RequestId, forward};

#[test]
/// 模拟退出后无人消费 UI 队列，超时后抵达的闭包不能再执行。
fn unconsumed_delivery_is_rejected_and_late_claim_is_cancelled() {
    let delivery = super::Delivery::new();
    assert!(!delivery.wait_for(Duration::ZERO));
    assert!(!delivery.claim());
}

#[test]
/// UI 已领取的请求只确认一次，不会被等待期限误判成待重试。
fn claimed_delivery_is_acknowledged_once() {
    let delivery = super::Delivery::new();
    let queued = delivery.clone();
    assert!(queued.claim());
    assert!(delivery.wait());
    assert!(!queued.claim());
}

#[test]
/// 半条消息不能阻止实例退出和后续接管。
fn unfinished_connection_does_not_hold_the_instance_on_shutdown() {
    use std::io::Write;
    let directory = tempfile::tempdir().unwrap();
    let primary = Instance::open(directory.path(), Request::Activate, |_| true).unwrap();
    let endpoint: super::Endpoint =
        serde_json::from_slice(&std::fs::read(directory.path().join("instance.json")).unwrap())
            .unwrap();
    let mut connection = std::net::TcpStream::connect(("127.0.0.1", endpoint.port)).unwrap();
    connection.write_all(&100_u32.to_be_bytes()).unwrap();
    let began = std::time::Instant::now();
    drop(primary);
    assert!(began.elapsed() < Duration::from_secs(1));
    assert!(
        Instance::open(directory.path(), Request::Activate, |_| true)
            .unwrap()
            .is_some()
    );
}

#[test]
/// 即使持续有字节到达，请求读取也必须遵守整条消息的截止时间。
fn slow_reader_obeys_the_absolute_deadline() {
    use std::{
        io::Write,
        net::{TcpListener, TcpStream},
        sync::atomic::AtomicBool,
        time::Instant,
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut writer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut reader, _) = listener.accept().unwrap();
    let feeder = std::thread::spawn(move || {
        for _ in 0..50 {
            if writer.write_all(&[1]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    let mut bytes = [0; 100];
    let start = Instant::now();
    let error = super::read_request(
        &mut reader,
        &mut bytes,
        start + Duration::from_millis(150),
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_millis(500));
    drop(reader);
    feeder.join().unwrap();
}

#[test]
/// 已有实例拒绝请求时，次实例不能获得工作区所有权。
fn rejected_request_does_not_create_a_second_owner() {
    let directory = tempfile::tempdir().unwrap();
    let (sender, receiver) = mpsc::channel();
    let _primary = Instance::open(directory.path(), Request::Activate, move |request| {
        sender.send(request).unwrap();
        false
    })
    .unwrap();
    let error = Instance::open_with_retry_window(
        directory.path(),
        Request::Activate,
        Duration::ZERO,
        |_| panic!("不得接管"),
    )
    .err()
    .expect("次实例必须在截止时返回错误");
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert_eq!(receiver.try_recv().unwrap(), Request::Activate);
}

#[test]
/// 转发原始中文路径，并在首实例退出后验证锁可接管。
fn another_instance_forwards_unicode_paths_and_the_lock_can_be_reused() {
    let directory = tempfile::tempdir().unwrap();
    let (sender, receiver) = mpsc::channel();
    let primary = Instance::open(directory.path(), Request::Activate, move |request| {
        sender.send(request).is_ok()
    })
    .unwrap();
    assert!(primary.is_some());
    let document = directory.path().join("命盘 #1.ziwei");
    let secondary = Instance::open(
        directory.path(),
        Request::Open(vec![document.clone()]),
        |_| panic!("次实例不应接收请求"),
    )
    .unwrap();
    assert!(secondary.is_none());
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
        Request::Open(vec![document])
    );
    drop(primary);
    assert!(
        Instance::open(directory.path(), Request::Activate, |_| true)
            .unwrap()
            .is_some()
    );
}

#[test]
/// 同一请求中的多个路径保持顺序，由应用层决定是否接受。
fn external_request_preserves_multiple_paths() {
    let directory = tempfile::tempdir().unwrap();
    let (sender, receiver) = mpsc::channel();
    let _primary = Instance::open(directory.path(), Request::Activate, move |request| {
        sender.send(request).is_ok()
    })
    .unwrap();
    let paths = vec![PathBuf::from("一.ziwei"), PathBuf::from("two #.ziwei")];
    assert!(
        Instance::open(directory.path(), Request::Open(paths.clone()), |_| true)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
        Request::Open(paths)
    );
}

#[test]
/// 同一请求的重试只执行一次，但重复投递仍会得到已接收确认。
fn retry_with_the_same_request_id_executes_the_handler_once() {
    let directory = tempfile::tempdir().unwrap();
    let (sender, receiver) = mpsc::channel();
    let calls = Arc::new(AtomicUsize::new(0));
    let handler_calls = calls.clone();
    let _primary = Instance::open(directory.path(), Request::Activate, move |request| {
        handler_calls.fetch_add(1, Ordering::SeqCst);
        sender.send(request).is_ok()
    })
    .unwrap();
    let endpoint = directory.path().join("instance.json");
    let request_id = RequestId([7; 16]);
    let request = Request::Open(vec![PathBuf::from("命盘.ziwei")]);

    assert!(forward(&endpoint, &request_id, &request, Duration::from_secs(1)).is_ok());
    assert!(forward(&endpoint, &request_id, &request, Duration::from_secs(1)).is_ok());

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        request
    );
    assert!(receiver.recv_timeout(Duration::from_millis(100)).is_err());
}

#[test]
/// 不同启动请求即使内容相同也保持原有打开行为。
fn different_request_ids_execute_separately() {
    let directory = tempfile::tempdir().unwrap();
    let (sender, receiver) = mpsc::channel();
    let _primary = Instance::open(directory.path(), Request::Activate, move |request| {
        sender.send(request).is_ok()
    })
    .unwrap();
    let endpoint = directory.path().join("instance.json");
    let request = Request::Open(vec![PathBuf::from("命盘.ziwei")]);

    assert!(
        forward(
            &endpoint,
            &RequestId([1; 16]),
            &request,
            Duration::from_secs(1)
        )
        .is_ok()
    );
    assert!(
        forward(
            &endpoint,
            &RequestId([2; 16]),
            &request,
            Duration::from_secs(1)
        )
        .is_ok()
    );

    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        request
    );
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        request
    );
}

#[test]
/// 未被 UI 领取的请求不进入去重缓存，同一请求随后可以安全重试。
fn unclaimed_request_can_be_retried_with_the_same_id() {
    let directory = tempfile::tempdir().unwrap();
    let (sender, receiver) = mpsc::channel();
    let calls = Arc::new(AtomicUsize::new(0));
    let handler_calls = calls.clone();
    let _primary = Instance::open(directory.path(), Request::Activate, move |request| {
        let attempt = handler_calls.fetch_add(1, Ordering::SeqCst);
        sender.send(request).unwrap();
        attempt > 0
    })
    .unwrap();
    let endpoint = directory.path().join("instance.json");
    let request_id = RequestId([3; 16]);
    let request = Request::Open(vec![PathBuf::from("命盘.ziwei")]);

    assert!(forward(&endpoint, &request_id, &request, Duration::from_secs(1)).is_err());
    assert!(forward(&endpoint, &request_id, &request, Duration::from_secs(1)).is_ok());

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        request
    );
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        request
    );
}

#[test]
/// 响应在途或丢失时，重试不能再次执行已经领取的请求。
fn lost_acknowledgement_is_recovered_without_replaying_the_request() {
    let directory = tempfile::tempdir().unwrap();
    let (started, handling) = mpsc::channel();
    let (release, wait_for_release) = mpsc::channel();
    let calls = Arc::new(AtomicUsize::new(0));
    let handler_calls = calls.clone();
    let _primary = Instance::open(directory.path(), Request::Activate, move |request| {
        handler_calls.fetch_add(1, Ordering::SeqCst);
        started.send(request).unwrap();
        wait_for_release.recv().unwrap();
        true
    })
    .unwrap();
    let endpoint = directory.path().join("instance.json");
    let request_id = RequestId([4; 16]);
    let request = Request::Open(vec![PathBuf::from("命盘.ziwei")]);

    let first_endpoint = endpoint.clone();
    let first_request = request.clone();
    let first = thread::spawn(move || {
        forward(
            &first_endpoint,
            &request_id,
            &first_request,
            Duration::from_millis(40),
        )
    });
    assert_eq!(
        handling.recv_timeout(Duration::from_secs(1)).unwrap(),
        request
    );
    assert!(first.join().unwrap().is_err());

    release.send(()).unwrap();
    let retry_endpoint = endpoint.clone();
    let retry_request = request.clone();
    let retry = thread::spawn(move || {
        forward(
            &retry_endpoint,
            &request_id,
            &retry_request,
            Duration::from_secs(1),
        )
    });
    assert!(retry.join().unwrap().is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
/// 失败的转发在总重试期限到达后必须返回错误，而不是把单次失败当成成功。
fn failed_forward_retries_within_one_total_deadline() {
    let directory = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let handler_calls = calls.clone();
    let _primary = Instance::open(directory.path(), Request::Activate, move |_| {
        handler_calls.fetch_add(1, Ordering::SeqCst);
        false
    })
    .unwrap();
    let error = Instance::open_with_retry_window(
        directory.path(),
        Request::Activate,
        Duration::from_millis(500),
        |_| panic!("不得接管"),
    )
    .err()
    .expect("总重试期限到达时必须失败");

    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(calls.load(Ordering::SeqCst) >= 2);
}

#[test]
#[ignore = "由另一项测试启动的子进程"]
/// 使用父测试提供的目录与草稿路径，只负责从子进程投递。
fn forwarding_child_process() {
    let directory = std::env::var_os("ZHIJI_TEST_INSTANCE_DIR").expect("测试目录");
    let path = std::env::var_os("ZHIJI_TEST_INSTANCE_DOCUMENT").expect("测试文件");
    assert!(
        Instance::open(
            std::path::Path::new(&directory),
            Request::Open(vec![path.into()]),
            |_| false
        )
        .unwrap()
        .is_none()
    );
}

#[test]
/// 使用真实子进程验证请求到达已有实例。
fn separate_process_delivers_its_file_to_the_running_instance() {
    let directory = tempfile::tempdir().unwrap();
    let (sender, receiver) = mpsc::channel();
    let _primary = Instance::open(directory.path(), Request::Activate, move |request| {
        sender.send(request).is_ok()
    })
    .unwrap();
    let path = directory.path().join("另一个进程 #.ziwei");
    let test_name = format!(
        "{}::forwarding_child_process",
        module_path!().split_once("::").unwrap().1
    );
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test_name, "--ignored"])
        .env("ZHIJI_TEST_INSTANCE_DIR", directory.path())
        .env("ZHIJI_TEST_INSTANCE_DOCUMENT", &path)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
        Request::Open(vec![path])
    );
}
