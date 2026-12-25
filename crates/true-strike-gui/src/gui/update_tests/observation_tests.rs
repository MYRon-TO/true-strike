use super::*;
use crate::{
    app_controller::{message::ChannelSummary, snapshot::InspectionSource},
    domain::{frame::FrameSet, id::InspectionIdGenerator},
    inspection::{
        message::InspectionMetadata,
        result::{DecisionRuleKind, InspectionError},
    },
};
use layout::{Panel::Observation, Visibility};
use observation::Source;
use workspace::Action;

#[tokio::test]
async fn viewing_a_test_follows_only_its_channel_and_never_retargets_the_editor() {
    let (mut shell, sender) = edit_channels::fixture();
    let _ = update(
        &mut shell,
        Message::Channel(channels::Action::Select(main_channel())),
    );
    let stage = shell.stage_selection.selected().unwrap().clone();
    shell.shape_form.maximum_translation_x_px = "31".into();
    let _ = update(
        &mut shell,
        Message::Layout(layout::Message::Close(Observation)),
    );
    let ids = InspectionIdGenerator::new();
    let frames = FrameIdGenerator::new();
    let other = ChannelId::new("other").unwrap();
    let replace = |shell: &mut Shell, channel: ChannelId| {
        let inspection = ids.next();
        let frame_id = frames.next();
        let frame = Arc::new(Frame::new(
            frame_id,
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![1, 2, 3]).unwrap(),
        ));
        let set = FrameSet::new([(channel.clone(), frame)]).unwrap();
        sender.send_modify(|snapshot| {
            let Screen::Edit(edit) = &mut snapshot.screen else {
                panic!()
            };
            edit.presentation_source = Some(InspectionSource {
                channels: vec![ChannelSummary {
                    channel_id: channel.clone(),
                    display_name: "测试原名".into(),
                }],
                draft_content_id: Some(edit.draft.draft_content_id),
            });
            edit.presentation = Some(Arc::new(InspectionPresentation::new(
                InspectionMetadata::new(
                    inspection,
                    edit.mode_session_id,
                    InspectionKind::Test,
                    InspectionScope::Workpiece,
                    set.frame_ids(),
                    edit.draft.scheme_id.clone(),
                    1,
                    UtcTimestamp::new(1, 0).unwrap(),
                ),
                set,
                vec![],
                InspectionPresentationOutcome::Failed(InspectionError::DecisionEvaluationFailed {
                    decision_rule_kind: DecisionRuleKind::Expression,
                    code: "failed".into(),
                    diagnostic: String::new(),
                }),
            )));
        });
        let _ = update(shell, Message::Refresh);
        (inspection, frame_id)
    };
    use result_views::{Action as FeedbackAction, Category};
    let _ = update(
        &mut shell,
        Message::Feedback(FeedbackAction::Select(Category::Reference)),
    );
    assert_eq!(
        result_views::feedback_view(&shell, workspace::screen(&shell).unwrap())
            .as_widget()
            .size()
            .width,
        iced::Length::Fill
    );
    let (first, _) = replace(&mut shell, other.clone());
    assert_eq!(shell.feedback.category, Category::Reference);
    assert!(shell.feedback.unread(Category::Test));
    assert!(shell.feedback.unread(Category::Issues));
    let _ = update(
        &mut shell,
        Message::Feedback(FeedbackAction::Select(Category::Test)),
    );
    let _ = result_views::feedback_view(&shell, workspace::screen(&shell).unwrap());
    assert!(!shell.feedback.unread(Category::Test));
    assert_eq!(shell.workspace.source, Source::Live);
    assert_eq!(
        shell.workspace.layout.visibility(Observation),
        Visibility::Hidden
    );
    let view = Message::Workspace(Action::ViewTest(first, other.clone()));
    let _ = update(&mut shell, view.clone());
    assert_eq!(shell.workspace.source, Source::Test);
    assert_eq!(
        shell.workspace.layout.visibility(Observation),
        Visibility::Expanded
    );
    let (second, frame) = replace(&mut shell, other.clone());
    let image = shell.workspace.test_image.as_ref().unwrap();
    assert_eq!(
        (image.inspection, &image.channel, image.frame_id),
        (second, &other, frame)
    );
    let _ = observation::preview_panel(&shell, workspace::screen(&shell).unwrap());
    install_live_frame(&mut shell);
    let _ = update(
        &mut shell,
        Message::RoiPressed(iced::Point::ORIGIN, iced::Rectangle::default()),
    );
    assert!(!shell.roi_selection.is_dragging());
    let (third, _) = replace(&mut shell, main_channel());
    assert_eq!(shell.presentation.as_ref().unwrap().inspection, third);
    assert_eq!(shell.workspace.source, Source::Test);
    assert!(shell.workspace.test_image.is_none());
    let _ = update(&mut shell, view);
    assert!(shell.workspace.test_image.is_none());
    assert_eq!(shell.workspace.live, Some(main_channel()));
    assert_eq!(shell.edit_channel, Some(main_channel()));
    assert_eq!(shell.stage_selection.selected(), Some(&stage));
    assert_eq!(shell.shape_form.maximum_translation_x_px, "31");
    edit_channels::cleanup(shell).await;
}

#[tokio::test]
async fn live_drag_uses_the_new_form_and_switching_source_cancels_a_late_release() {
    let (mut shell, _sender) = edit_channels::fixture();
    let _ = update(
        &mut shell,
        Message::Channel(channels::Action::Select(main_channel())),
    );
    install_live_frame(&mut shell);
    let original = shell.shape_form.clone();
    let image = iced::Rectangle::new(iced::Point::new(10.0, 30.0), iced::Size::new(200.0, 100.0));
    let press = Message::RoiPressed(iced::Point::new(0.1, 0.2), image);
    let release = Message::RoiReleased(Some(iced::Point::new(0.5, 0.6)));
    shell.workspace.new_stage = true;
    let _ = update(&mut shell, press.clone());
    assert!(!shell.roi_selection.is_dragging());
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ColorMeanMatch);
    let _ = update(&mut shell, press.clone());
    let _ = update(&mut shell, release);
    let pending = shell.insert_form.roi().unwrap();
    assert!((pending.width - 0.4).abs() < 1e-6);
    assert_eq!(shell.shape_form, original);
    let _ = update(&mut shell, press);
    assert!(shell.roi_selection.is_dragging());
    let _ = update(
        &mut shell,
        Message::Workspace(Action::Live(ChannelId::new("other").unwrap())),
    );
    let _ = update(
        &mut shell,
        Message::RoiReleased(Some(iced::Point::new(0.9, 0.9))),
    );
    assert_eq!(shell.insert_form.roi().unwrap(), pending);
    edit_channels::cleanup(shell).await;
}

#[tokio::test]
async fn cursor_leaving_window_cancels_roi_before_a_late_release() {
    use iced::{Event, Point, Rectangle, Size, advanced::Shell as EventShell, mouse};
    let (mut shell, _sender) = edit_channels::fixture();
    let _ = update(
        &mut shell,
        Message::Channel(channels::Action::Select(main_channel())),
    );
    install_live_frame(&mut shell);
    let original = shell.shape_form.clone();
    let image = Rectangle::with_size(Size::new(200.0, 100.0));
    let _ = update(&mut shell, Message::RoiPressed(Point::new(0.1, 0.2), image));
    assert!(shell.roi_selection.is_dragging());

    // Both events can be queued before the canvas is rebuilt.
    let mut messages = vec![];
    for (event, cursor) in [
        (mouse::Event::CursorLeft, mouse::Cursor::Unavailable),
        (
            mouse::Event::ButtonReleased(mouse::Button::Left),
            mouse::Cursor::Available(Point::new(160.0, 90.0)),
        ),
    ] {
        roi::handle_drag(
            &Event::Mouse(event),
            cursor,
            image,
            &mut EventShell::new(&mut messages),
        );
    }
    assert!(matches!(
        messages.as_slice(),
        [Message::RoiReleased(None), Message::RoiReleased(Some(_))]
    ));
    for message in messages {
        let _ = update(&mut shell, message);
        assert!(!shell.roi_selection.is_dragging());
        assert_eq!(shell.shape_form, original);
    }
    edit_channels::cleanup(shell).await;
}
