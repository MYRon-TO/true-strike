use super::*;

    use crate::domain::{
        frame::Rgb8Image,
        id::{FrameIdGenerator, StageId},
        time::UtcTimestamp,
    };
    use crate::inspection::cancellation::CancellationTrigger;
    use crate::scheme::registry::{CancellationObservationMode, OperatorRegistry};
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static MODE: AtomicUsize = AtomicUsize::new(0);
    static PRODUCER_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn producer(
        _: &Frame,
        p: &[ArtifactParameter],
        _: &CancellationObserver,
    ) -> DerivedArtifactOutcome<i64> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        match MODE.load(Ordering::SeqCst) {
            1 => DerivedArtifactOutcome::Failed(DerivedArtifactError {
                code: "artifact.scaled.execution.failed".into(),
                diagnostic: "synthetic".into(),
            }),
            2 => DerivedArtifactOutcome::Cancelled,
            _ => match p {
                [ArtifactParameter::Int64(v)] => {
                    DerivedArtifactOutcome::Completed(Arc::new(*v * 2))
                }
                _ => panic!("bad parameters"),
            },
        }
    }

    fn descriptor() -> DerivedArtifactDescriptor {
        DerivedArtifactDescriptor::new(
            ArtifactKind::new("scaled"),
            ArtifactType::Int64,
            "one Int64 scale",
            vec!["artifact.scaled.execution.failed".into()],
            CancellationContract {
                observation_mode: CancellationObservationMode::BoundedByWholeInvocation,
                checkpoints: vec![],
                max_work_between_checkpoints: String::new(),
                max_cancel_latency: std::time::Duration::from_millis(1),
                cleanup_contract: "no retained values".into(),
            },
            producer,
        )
    }

    fn make_frame() -> Frame {
        Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(0, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![0; 3]).unwrap(),
        )
    }

    fn bound(value: i64) -> BoundArtifactKey {
        BoundArtifactKey {
            artifact_kind: "scaled".into(),
            artifact_type: ArtifactType::Int64,
            parameters: vec![ParameterValue::Int64(value)],
        }
    }
    fn key(value: i64) -> ArtifactKey<i64> {
        ArtifactKey::new(
            ArtifactKind::new("scaled"),
            ArtifactType::Int64,
            vec![ArtifactParameter::Int64(value)],
        )
    }

    fn synthetic_consume(
        context: &mut crate::inspection::operator::OperatorExecutionContext<'_>,
        key: &ArtifactKey<i64>,
        wrapper: &str,
    ) -> Arc<i64> {
        let DerivedArtifactOutcome::Completed(value) = context.artifacts.request(key, wrapper)
        else {
            panic!("synthetic consumer expected a completed artifact")
        };
        value
    }

    #[test]
    fn success_is_shared_once_and_parameters_distinguish_keys() {
        let _guard = PRODUCER_TEST_LOCK.lock().unwrap();
        CALLS.store(0, Ordering::SeqCst);
        MODE.store(0, Ordering::SeqCst);
        let frame = make_frame();
        let (_, cancellation) = CancellationTrigger::new();
        let producers = vec![descriptor()];
        let wrappers = vec!["operator.consumer.execution.artifact_failed".into()];
        let mut provider = TaskArtifactProvider::new(
            &frame,
            &producers,
            &cancellation,
            &[bound(3), bound(4)],
            &wrappers,
        );
        let first = {
            let stage_id = StageId::new("consumer").unwrap();
            let mut context = crate::inspection::operator::OperatorExecutionContext {
                stage_id: &stage_id,
                frame: Some(&frame),
                prior_outputs: &[],
                artifacts: &mut provider,
                cancellation: &cancellation,
            };
            synthetic_consume(&mut context, &key(3), &wrappers[0])
        };
        let DerivedArtifactOutcome::Completed(second) = provider.request(&key(3), &wrappers[0])
        else {
            panic!()
        };
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(*first, 6);
        assert!(
            matches!(provider.request(&key(4), &wrappers[0]), DerivedArtifactOutcome::Completed(v) if *v == 8)
        );
        assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn stage_views_share_task_cache_and_isolate_permissions() {
        let _guard = PRODUCER_TEST_LOCK.lock().unwrap();
        CALLS.store(0, Ordering::SeqCst);
        MODE.store(0, Ordering::SeqCst);
        let frame = make_frame();
        let (_, cancellation) = CancellationTrigger::new();
        let producers = vec![descriptor()];
        let wrappers = vec![
            "operator.first.execution.artifact_failed".into(),
            "operator.second.execution.artifact_failed".into(),
        ];
        let keys = vec![bound(3), bound(4)];
        let mut provider =
            TaskArtifactProvider::new(&frame, &producers, &cancellation, &keys, &wrappers);
        let first = {
            let allowed = vec![bound(3)];
            let mut view = provider.stage_view(&allowed, &wrappers[..1]);
            let DerivedArtifactOutcome::Completed(value) = (&mut view
                as &mut dyn crate::inspection::operator::ArtifactProvider)
                .request(&key(3), &wrappers[0])
            else {
                panic!()
            };
            value
        };
        let second = {
            let allowed = vec![bound(3)];
            let mut view = provider.stage_view(&allowed, &wrappers[1..]);
            let DerivedArtifactOutcome::Completed(value) = (&mut view
                as &mut dyn crate::inspection::operator::ArtifactProvider)
                .request(&key(3), &wrappers[1])
            else {
                panic!()
            };
            value
        };
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);

        let allowed = vec![bound(3)];
        let mut view = provider.stage_view(&allowed, &wrappers[..1]);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                (&mut view as &mut dyn crate::inspection::operator::ArtifactProvider)
                    .request::<i64>(&key(4), &wrappers[0]);
            }))
            .is_err()
        );
    }

    #[test]
    fn failure_and_cancellation_are_not_cached() {
        let _guard = PRODUCER_TEST_LOCK.lock().unwrap();
        CALLS.store(0, Ordering::SeqCst);
        let frame = make_frame();
        let (_, cancellation) = CancellationTrigger::new();
        let producers = vec![descriptor()];
        let wrappers = vec!["operator.consumer.execution.artifact_failed".into()];
        let mut provider =
            TaskArtifactProvider::new(&frame, &producers, &cancellation, &[bound(3)], &wrappers);
        MODE.store(1, Ordering::SeqCst);
        assert!(
            matches!(provider.request(&key(3), &wrappers[0]), DerivedArtifactOutcome::Failed(e) if e.code == wrappers[0] && e.diagnostic.contains("scaled") && e.diagnostic.contains("artifact.scaled.execution.failed"))
        );
        MODE.store(2, Ordering::SeqCst);
        assert!(matches!(
            provider.request(&key(3), &wrappers[0]),
            DerivedArtifactOutcome::Cancelled
        ));
        MODE.store(0, Ordering::SeqCst);
        assert!(matches!(
            provider.request(&key(3), &wrappers[0]),
            DerivedArtifactOutcome::Completed(_)
        ));
        assert_eq!(CALLS.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn undeclared_and_type_mismatches_panic() {
        let frame = make_frame();
        let (_, cancellation) = CancellationTrigger::new();
        let producers = vec![descriptor()];
        let wrappers = vec!["operator.consumer.execution.artifact_failed".into()];
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| TaskArtifactProvider::new(
                &frame,
                &producers,
                &cancellation,
                &[bound(3)],
                &wrappers
            )
            .request(&key(4), &wrappers[0])))
            .is_err()
        );
        let wrong = ArtifactKey::<String>::new(
            ArtifactKind::new("scaled"),
            ArtifactType::Int64,
            vec![ArtifactParameter::Int64(3)],
        );
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| TaskArtifactProvider::new(
                &frame,
                &producers,
                &cancellation,
                &[bound(3)],
                &wrappers
            )
            .request(&wrong, &wrappers[0])))
            .is_err()
        );
        let wrong_type = ArtifactKey::<i64>::new(
            ArtifactKind::new("scaled"),
            ArtifactType::String,
            vec![ArtifactParameter::Int64(3)],
        );
        let allowed = BoundArtifactKey {
            artifact_kind: "scaled".into(),
            artifact_type: ArtifactType::String,
            parameters: vec![ParameterValue::Int64(3)],
        };
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| TaskArtifactProvider::new(
                &frame,
                &producers,
                &cancellation,
                &[allowed],
                &wrappers
            )
            .request(&wrong_type, &wrappers[0])))
            .is_err()
        );
    }

    #[test]
    fn provider_drop_releases_frame_borrow_and_cache() {
        let _guard = PRODUCER_TEST_LOCK.lock().unwrap();
        MODE.store(0, Ordering::SeqCst);
        let mut frame = make_frame();
        let (_, cancellation) = CancellationTrigger::new();
        let producers = vec![descriptor()];
        let wrappers = vec!["operator.consumer.execution.artifact_failed".into()];
        {
            let mut provider = TaskArtifactProvider::new(
                &frame,
                &producers,
                &cancellation,
                &[bound(3)],
                &wrappers,
            );
            let _ = provider.request(&key(3), &wrappers[0]);
        }
        frame = make_frame();
        assert_eq!(frame.image().pixels(), &[0, 0, 0]);
    }

    #[test]
    fn unified_registry_accepts_synthetic_producer() {
        let registry = OperatorRegistry::new_with_artifacts(
            vec![],
            vec![descriptor()],
            std::time::Duration::from_millis(300),
        );
        assert!(
            registry
                .artifact_descriptor(&ArtifactKind::new("scaled"))
                .is_some()
        );
    }
