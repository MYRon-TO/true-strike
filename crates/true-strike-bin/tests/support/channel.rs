pub use true_strike_application::app_controller::message::PairingSource;
use true_strike_application::{
    app_controller::{
        binding::CameraBinding,
        message::{ApplyEditBindingsResponse, BeginPairingResponse, PairingId},
        snapshot::Screen,
    },
    application::runtime::ApplicationPort,
    domain::id::ChannelId,
};
pub async fn begin(application: &ApplicationPort, source: PairingSource) -> PairingId {
    let BeginPairingResponse::PairingStarted { pairing_id, .. } =
        application.client.begin_pairing(source).await
    else {
        panic!("pairing failed")
    };
    pairing_id
}

pub fn main_channel() -> ChannelId {
    ChannelId::new("main").unwrap()
}

pub fn main_binding() -> Vec<CameraBinding> {
    vec![CameraBinding {
        channel_id: main_channel(),
        device_id: "camera-0".into(),
    }]
}

pub async fn open_main(application: &ApplicationPort) {
    let (session, version) = match &application.snapshots.borrow().screen {
        Screen::Edit(edit) => (edit.mode_session_id, edit.draft.draft_version),
        _ => panic!("expected edit"),
    };
    let id = begin(application, PairingSource::Edit(session)).await;
    assert_eq!(
        application
            .client
            .apply_edit_bindings(
                id,
                version,
                main_binding().into_iter().map(Into::into).collect()
            )
            .await,
        ApplyEditBindingsResponse::EditBindingsApplied(main_binding())
    );
}
