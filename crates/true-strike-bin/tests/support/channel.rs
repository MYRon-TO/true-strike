use true_strike_application::{
    app_controller::{binding::CameraBinding, message::OpenEditChannelsResponse},
    application::runtime::ApplicationPort,
    domain::id::ChannelId,
};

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
    assert_eq!(
        application.client.open_edit_channels(main_binding()).await,
        OpenEditChannelsResponse::ChannelsOpened(vec![main_channel()])
    );
}
