use super::*;

#[test]
fn status_text_maps_every_closed_variant_without_internal_ids() {
    use crate::{
        app_controller::snapshot::{ForegroundOperation, PreviousSessionActivity},
        domain::id::CommandSeqGenerator,
        inspection::message::CancellationReason,
    };

    use crate::camera::message::CameraStopReason::{CaptureInterrupted, Requested};
    assert_eq!(texts::camera_status_text(None), "未打开");
    assert_eq!(
        texts::camera_status_text(Some(CameraActorProjection::NotStarted)),
        "未打开"
    );
    assert_eq!(
        texts::camera_status_text(Some(CameraActorProjection::Capturing)),
        "采集中"
    );
    assert_eq!(
        texts::camera_status_text(Some(CameraActorProjection::Stopping(Requested))),
        "停止中"
    );
    assert_eq!(
        texts::camera_status_text(Some(CameraActorProjection::Stopped(Requested))),
        "已停止"
    );
    assert!(
        texts::camera_status_text(Some(CameraActorProjection::Stopped(CaptureInterrupted)))
            .contains("中断")
    );

    let current = metadata(InspectionKind::Test);
    let statuses = [
        (InspectionStatus::Unavailable, "不可用"),
        (InspectionStatus::Idle, "空闲"),
        (InspectionStatus::Running(current.clone()), "执行中"),
        (
            InspectionStatus::Cancelling {
                metadata: current.clone(),
                reason: CancellationReason::Timeout,
            },
            "取消中",
        ),
        (
            InspectionStatus::BusyWithPreviousSession {
                metadata: current,
                activity: PreviousSessionActivity::Running,
            },
            "上一会话仍忙",
        ),
    ];
    for (status, expected) in statuses {
        assert_eq!(texts::inspection_status_text(&status), expected);
    }

    let sequence = CommandSeqGenerator::new().next();
    let operations = [
        ForegroundOperation::ListingSchemeChannels,
        ForegroundOperation::OpeningCamera,
        ForegroundOperation::EnumeratingCameraDevices,
        ForegroundOperation::EnteringEditMode,
        ForegroundOperation::EnteringProductionMode,
        ForegroundOperation::ReturningHome,
        ForegroundOperation::ModifyingDraft,
        ForegroundOperation::ValidatingDraft,
        ForegroundOperation::SavingDraft,
        ForegroundOperation::StartingTestInspection,
        ForegroundOperation::StartingProductionInspection,
    ];
    for operation in operations {
        let displayed = texts::command_status_text(CommandStatus::Executing {
            command_seq: sequence,
            operation,
        });
        assert!(displayed.starts_with("正在"));
        assert!(!displayed.contains("command_seq"));
        assert!(
            !displayed
                .chars()
                .any(|character| character.is_ascii_digit())
        );
    }
}

#[test]
fn response_text_keeps_actionable_error_classes_distinct_and_hides_diagnostics() {
    use crate::scheme::{
        ConfigLoadPhase, ConfigLocation, ConfigSavePhase, ParameterPath, StageLocation,
    };

    let no_frame = inspection_response_text(&StartProductionInspectionResponse::NoFrame(
        ChannelId::new("left").unwrap(),
    ));
    let busy = inspection_response_text(&StartProductionInspectionResponse::Busy(metadata(
        InspectionKind::Production,
    )));
    let load = enter_response_text(&EnterProductionModeResponse::ConfigLoadFailed {
        config_path: "missing.json".into(),
        phase: ConfigLoadPhase::Open,
        diagnostic: "private load diagnostic".into(),
    });
    let invalid = enter_response_text(&EnterProductionModeResponse::ConfigInvalid {
        location: ConfigLocation::Stage {
            channel_index: 0,
            index: 2,
            location: StageLocation::Parameters(ParameterPath::root()),
        },
        code: "config.stage.invalid".into(),
        diagnostic: "private validation diagnostic".into(),
    });
    let display_name_invalid = enter_response_text(&EnterProductionModeResponse::ConfigInvalid {
        location: ConfigLocation::Stage {
            channel_index: 0,
            index: 1,
            location: StageLocation::DisplayName,
        },
        code: "stage.display_name.invalid".into(),
        diagnostic: "private display diagnostic".into(),
    });
    let save = texts::save_response_text(&SaveDraftResponse::ConfigSaveFailed {
        config_path: "scheme.json".into(),
        phase: ConfigSavePhase::ReplaceOriginal,
        diagnostic: "private save diagnostic".into(),
    });

    assert!(no_frame.starts_with("无可用帧"));
    assert!(busy.starts_with("检查繁忙"));
    assert!(load.starts_with("配置加载失败"));
    assert!(invalid.starts_with("配置无效"));
    assert!(invalid.contains("第 3 个阶段的参数字段"));
    assert!(invalid.contains("config.stage.invalid"));
    assert!(display_name_invalid.contains("第 2 个阶段的显示名称字段"));
    assert!(save.starts_with("保存失败"));
    for text in [&load, &invalid, &save] {
        assert!(!text.contains("private"));
    }
}

#[test]
fn production_space_shortcut_ignores_other_keys_and_key_repeat() {
    use iced::keyboard::{Key, key::Named};

    assert!(matches!(
        production_shortcut(&Key::Named(Named::Space), false),
        Some(Message::StartInspection)
    ));
    assert!(production_shortcut(&Key::Named(Named::Space), true).is_none());
    assert!(production_shortcut(&Key::Named(Named::Enter), false).is_none());
}

#[test]
fn newer_toast_replaces_the_expiration_deadline() {
    let mut shell = Shell::default();
    let started_at = Instant::now();

    shell.notice = Some("first".into());
    shell.reconcile_notice(None, started_at);
    let first_deadline = shell.notice_expires_at.unwrap();

    shell.notice = Some("second".into());
    shell.reconcile_notice(Some("first"), started_at + Duration::from_secs(1));
    let second_deadline = shell.notice_expires_at.unwrap();
    assert!(second_deadline > first_deadline);

    shell.reconcile_notice(Some("second"), first_deadline);
    assert_eq!(shell.notice.as_deref(), Some("second"));

    shell.reconcile_notice(Some("second"), second_deadline);
    assert!(shell.notice.is_none());
    assert!(shell.notice_expires_at.is_none());
}
