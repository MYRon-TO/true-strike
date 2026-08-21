        use super::*;
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn starting_then_running_home_without_waiting_for_a_frame() {
            let (mut app, camera, barrier, _projection, _events) = controller();
            assert_eq!(
                app.snapshots.borrow().lifecycle,
                ApplicationLifecycle::Starting
            );
            assert!(matches!(
                app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Unavailable
            ));
            app.wait_until_running().await;
            assert_eq!(
                app.snapshots.borrow().lifecycle,
                ApplicationLifecycle::Running
            );
            assert!(matches!(
                app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Home
            ));
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
