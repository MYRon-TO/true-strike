use super::*;

use crate::{
    app_controller::snapshot::ForegroundOperation,
    scheme::{ConfigLoadPhase, ConfigLocation, ConfigSavePhase},
};

pub(super) fn camera_status_text(status: Option<CameraActorProjection>) -> &'static str {
    use crate::camera::message::CameraStopReason::CaptureInterrupted;
    match status {
        None | Some(CameraActorProjection::NotStarted) => "未打开",
        Some(CameraActorProjection::Capturing) => "采集中",
        Some(
            CameraActorProjection::Stopped(CaptureInterrupted)
            | CameraActorProjection::Stopping(CaptureInterrupted),
        ) => "采集中断，请重新选择设备",
        Some(CameraActorProjection::Stopping(_)) => "停止中",
        Some(CameraActorProjection::Stopped(_)) => "已停止",
    }
}

pub(super) fn channel_query_error(response: &ListSchemeChannelsResponse) -> String {
    match response {
        ListSchemeChannelsResponse::InvalidMode(_) => "当前模式无法查询通道".into(),
        ListSchemeChannelsResponse::ShuttingDown => shutting_down_text(),
        ListSchemeChannelsResponse::ConfigLoadFailed {
            config_path,
            phase,
            diagnostic,
        } => {
            log_diagnostic("ConfigLoadFailed", None, diagnostic);
            config_load_failed_text(config_path, *phase)
        }
        ListSchemeChannelsResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => {
            log_diagnostic("ConfigInvalid", Some(code), diagnostic);
            config_invalid_text(location, code)
        }
        ListSchemeChannelsResponse::SchemeChannels(_) => unreachable!("successful channel query"),
    }
}

pub(super) fn command_status_text(status: CommandStatus) -> &'static str {
    match status {
        CommandStatus::Idle => "空闲",
        CommandStatus::Executing { operation, .. } => operation_text(operation),
    }
}

fn operation_text(operation: ForegroundOperation) -> &'static str {
    match operation {
        ForegroundOperation::ListingSchemeChannels => "正在查询方案通道",
        ForegroundOperation::ApplyingEditBindings => "正在确认编辑设备配对",
        ForegroundOperation::BeginningPairing => "正在准备设备配对",
        ForegroundOperation::StartingDevicePreview => "正在启动设备预览",
        ForegroundOperation::StoppingDevicePreview => "正在停止设备预览",
        ForegroundOperation::CancellingPairing => "正在取消设备配对",
        ForegroundOperation::EnteringEditMode => "正在进入编辑模式",
        ForegroundOperation::EnteringProductionMode => "正在进入生产模式",
        ForegroundOperation::ReturningHome => "正在返回主页",
        ForegroundOperation::ModifyingDraft => "正在修改草稿",
        ForegroundOperation::ExtractingColorTarget => "正在提取目标颜色",
        ForegroundOperation::ExtractingShapeTemplate => "正在提取轮廓模板",
        ForegroundOperation::ValidatingDraft => "正在校验",
        ForegroundOperation::SavingDraft => "正在保存",
        ForegroundOperation::StartingTestInspection => "正在启动测试检查",
        ForegroundOperation::StartingProductionInspection => "正在启动生产检查",
    }
}

pub(super) fn inspection_status_text(status: &InspectionStatus) -> &'static str {
    match status {
        InspectionStatus::Unavailable => "不可用",
        InspectionStatus::Idle => "空闲",
        InspectionStatus::Running(_) => "执行中",
        InspectionStatus::Cancelling { .. } => "取消中",
        InspectionStatus::BusyWithPreviousSession { .. } => "上一会话仍忙",
    }
}

pub(super) fn enter_edit_response_text(response: &EnterEditModeResponse) -> String {
    match response {
        EnterEditModeResponse::EnteredEditMode(_) => "已进入编辑模式".into(),
        EnterEditModeResponse::ShuttingDown => shutting_down_text(),
        EnterEditModeResponse::PairingInvalid(_) => "请先结束当前设备配对".into(),
        EnterEditModeResponse::InvalidMode(_) => {
            "当前模式无法进入编辑模式，请返回主页后重试".into()
        }
        EnterEditModeResponse::ConfigLoadFailed {
            config_path,
            phase,
            diagnostic,
        } => {
            log_diagnostic("ConfigLoadFailed", None, diagnostic);
            config_load_failed_text(config_path, *phase)
        }
        EnterEditModeResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => {
            log_diagnostic("ConfigInvalid", Some(code), diagnostic);
            config_invalid_text(location, code)
        }
    }
}

pub(super) fn validate_response_text(response: &ValidateDraftResponse) -> String {
    match response {
        ValidateDraftResponse::DraftValid => "校验通过".into(),
        ValidateDraftResponse::ShuttingDown => shutting_down_text(),
        ValidateDraftResponse::InvalidMode(_) => "当前模式无法校验草稿".into(),
        ValidateDraftResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => {
            log_diagnostic("ConfigInvalid", Some(code), diagnostic);
            config_invalid_text(location, code)
        }
    }
}

pub(super) fn save_response_text(response: &SaveDraftResponse) -> String {
    match response {
        SaveDraftResponse::DraftSaved { revision, .. } => {
            format!("保存成功，生产修订号：{revision}")
        }
        SaveDraftResponse::ShuttingDown => shutting_down_text(),
        SaveDraftResponse::InvalidMode(_) => "当前模式无法保存草稿".into(),
        SaveDraftResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => {
            log_diagnostic("ConfigInvalid", Some(code), diagnostic);
            config_invalid_text(location, code)
        }
        SaveDraftResponse::ConfigSaveFailed {
            config_path,
            phase,
            diagnostic,
        } => {
            log_diagnostic("ConfigSaveFailed", None, diagnostic);
            format!(
                "保存失败：{}。请检查文件权限和磁盘状态后重试。文件：{}",
                save_phase_text(*phase),
                config_path.display()
            )
        }
    }
}

pub(super) fn test_response_text(response: &StartTestInspectionResponse) -> String {
    match response {
        StartTestInspectionResponse::InspectionAccepted(_) => "测试检查已开始".into(),
        StartTestInspectionResponse::ShuttingDown => shutting_down_text(),
        StartTestInspectionResponse::InvalidMode(_) => "当前模式无法执行测试检查".into(),
        StartTestInspectionResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => {
            log_diagnostic("ConfigInvalid", Some(code), diagnostic);
            config_invalid_text(location, code)
        }
        StartTestInspectionResponse::NoFrame(channel) => {
            format!("{}（通道 {}）", no_frame_text(), channel.as_str())
        }
        StartTestInspectionResponse::CameraUnavailable(error) => camera_unavailable_text(error),
        StartTestInspectionResponse::Busy(_) => busy_text(),
    }
}

pub(super) fn production_channels_changed(response: &EnterProductionModeResponse) -> bool {
    use crate::app_controller::binding::BindingInvalidReason::{MissingChannel, UnknownChannel};
    matches!(response, EnterProductionModeResponse::BindingInvalid(error)
        if matches!(error.reason, MissingChannel | UnknownChannel))
}

pub(super) fn enter_response_text(response: &EnterProductionModeResponse) -> String {
    match response {
        EnterProductionModeResponse::EnteredProductionMode(_) => "已进入生产模式".into(),
        EnterProductionModeResponse::BindingInvalid(error)
            if production_channels_changed(response) =>
        {
            format!(
                "方案通道已变化（{}），请重新查询生产通道并选择摄像头",
                error.channel_id.as_str()
            )
        }
        EnterProductionModeResponse::ShuttingDown => shutting_down_text(),
        EnterProductionModeResponse::PairingInvalid(_) => "请先结束当前设备配对".into(),
        EnterProductionModeResponse::InvalidMode(_) => {
            "当前模式无法进入生产模式，请返回主页后重试".into()
        }
        EnterProductionModeResponse::ConfigLoadFailed {
            config_path,
            phase,
            diagnostic,
        } => {
            log_diagnostic("ConfigLoadFailed", None, diagnostic);
            config_load_failed_text(config_path, *phase)
        }
        EnterProductionModeResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => {
            log_diagnostic("ConfigInvalid", Some(code), diagnostic);
            config_invalid_text(location, code)
        }
        EnterProductionModeResponse::BindingInvalid(error) => binding_error_text(error),
        EnterProductionModeResponse::CameraUnavailable(error) => camera_unavailable_text(error),
    }
}

pub(super) fn inspection_response_text(response: &StartProductionInspectionResponse) -> String {
    match response {
        StartProductionInspectionResponse::InspectionAccepted(_) => "生产检查已开始".into(),
        StartProductionInspectionResponse::ShuttingDown => shutting_down_text(),
        StartProductionInspectionResponse::InvalidMode(_) => "当前模式无法执行生产检查".into(),
        StartProductionInspectionResponse::NoFrame(channel) => {
            format!("{}（通道 {}）", no_frame_text(), channel.as_str())
        }
        StartProductionInspectionResponse::CameraUnavailable(error) => {
            camera_unavailable_text(error)
        }
        StartProductionInspectionResponse::Busy(_) => busy_text(),
    }
}

pub(super) fn binding_error_text(error: &crate::app_controller::binding::BindingInvalid) -> String {
    use crate::app_controller::binding::BindingInvalidReason::*;
    let reason = match error.reason {
        MissingChannel => "缺少设备选择",
        UnknownChannel => "通道不存在，请重新查询",
        DuplicateChannel => "通道重复",
        EmptyDeviceId => "设备定位值为空",
        DuplicateDevice => "设备重复，请为各通道选择不同设备",
        UnknownDevice => "设备不在本次枚举中",
        OfflineInProduction => "生产通道不能离线",
    };
    format!("通道 {}：{reason}", error.channel_id.as_str())
}

pub(super) fn camera_unavailable_text(
    error: &crate::app_controller::message::CameraUnavailable,
) -> String {
    use crate::app_controller::message::CameraUnavailableReason::*;
    let reason = match error.reason {
        NotOpened => "摄像头未打开".into(),
        CaptureInterrupted => "采集中断，请重新选择设备".into(),
        OpenFailed(error) => camera_open_error_text(error),
    };
    format!("通道 {}：{reason}", error.channel_id.as_str())
}

pub(super) fn camera_open_error_text(error: crate::camera::adapter::CameraOpenError) -> String {
    match error {
        crate::camera::adapter::CameraOpenError::DeviceNotFound => "未找到所选摄像头".into(),
        crate::camera::adapter::CameraOpenError::DeviceBusy => "所选摄像头正被占用".into(),
        crate::camera::adapter::CameraOpenError::UnsupportedMode => {
            "所选摄像头不支持所需采集模式".into()
        }
        crate::camera::adapter::CameraOpenError::BackendInitializationFailed => {
            "摄像头后端初始化失败".into()
        }
    }
}

pub(super) fn shape_extraction_response_text(response: &ExtractShapeTemplateResponse) -> String {
    match response {
        ExtractShapeTemplateResponse::Candidate(_) => "轮廓候选已提取".into(),
        ExtractShapeTemplateResponse::ShuttingDown => shutting_down_text(),
        ExtractShapeTemplateResponse::InvalidMode(_) => "当前不在编辑模式，无法提取轮廓".into(),
        ExtractShapeTemplateResponse::DraftVersionConflict { .. } => {
            "草稿版本已变化，请基于最新版本重新提取".into()
        }
        ExtractShapeTemplateResponse::StageNotFound(_) => "目标阶段不存在，请重新选择阶段".into(),
        ExtractShapeTemplateResponse::OperatorMismatch { .. } => "目标阶段不是轮廓匹配算子".into(),
        ExtractShapeTemplateResponse::InvalidRoi => "搜索区域无效，请重新框选画面内区域".into(),
        ExtractShapeTemplateResponse::InvalidThresholds => "轮廓阈值无效，请检查高低阈值".into(),
        ExtractShapeTemplateResponse::NoFrame => "没有可用画面，请等待相机帧后重试".into(),
        ExtractShapeTemplateResponse::NoEdges => "搜索区域内没有检测到有效轮廓边缘".into(),
        ExtractShapeTemplateResponse::TooFewEdges => {
            "有效轮廓边缘过少，至少需要 32 个边缘点".into()
        }
        ExtractShapeTemplateResponse::TooManyEdges => {
            "有效轮廓边缘过多，超过 8192 个边缘点上限".into()
        }
        ExtractShapeTemplateResponse::ResourceLimitExceeded => "轮廓尺寸或容量超过资源上限".into(),
        ExtractShapeTemplateResponse::ExtractionFailed => "轮廓提取发生内部错误，请重试".into(),
    }
}

pub(super) fn modify_error_text(response: &ModifyDraftResponse) -> String {
    match response {
        ModifyDraftResponse::ConfigInvalid { code, .. }
            if code == crate::application::editing::STALE_AUTHORING_CODE =>
        {
            "候选已过期，请重新提取".into()
        }
        ModifyDraftResponse::ShuttingDown => shutting_down_text(),
        ModifyDraftResponse::DraftVersionConflict { .. } => {
            "草稿已更新，请基于最新内容重新修改".into()
        }
        ModifyDraftResponse::ConfigInvalid {
            location,
            code,
            diagnostic,
        } => {
            log_diagnostic("ConfigInvalid", Some(code), diagnostic);
            config_invalid_text(location, code)
        }
        ModifyDraftResponse::InvalidMode(_) => "当前草稿已不可编辑".into(),
        ModifyDraftResponse::DraftModified(_) => "草稿修改成功".into(),
    }
}

pub(super) fn extract_color_response_text(response: &ExtractColorTargetResponse) -> String {
    match response {
        ExtractColorTargetResponse::Candidate(_) => "目标颜色候选已生成，尚未应用".into(),
        ExtractColorTargetResponse::ShuttingDown => shutting_down_text(),
        ExtractColorTargetResponse::InvalidMode(_) => "当前模式无法提取目标颜色".into(),
        ExtractColorTargetResponse::DraftVersionConflict { .. } => {
            "草稿版本已过期，请基于最新草稿重新提取".into()
        }
        ExtractColorTargetResponse::StageNotFound(_) => {
            "目标阶段已不存在，请重新选择颜色阶段".into()
        }
        ExtractColorTargetResponse::OperatorMismatch { .. } => {
            "目标阶段算子类型已变化，请重新选择颜色阶段".into()
        }
        ExtractColorTargetResponse::NoFrame => "无可用帧：请等待实时预览画面后重新提取".into(),
        ExtractColorTargetResponse::ExtractionFailed(error) => {
            use crate::application::authoring::ColorExtractionFailure::*;
            match error {
                InvalidRoiEdge => "检测区域边界无效，请检查坐标和尺寸",
                RoiEdgeOutOfBounds | CoordinateOutOfBounds => "检测区域超出画面，请重新框选",
                EmptyRasterizedRoi => "检测区域内没有像素，请扩大区域",
                ArithmeticOverflow | PixelCountExceedsI64 => "检测区域超出计算上限，请缩小区域",
                NonFiniteResult => "颜色均值无效，请检查画面和检测区域",
            }
            .into()
        }
    }
}

pub(super) fn form_error_text(error: &form::FormError) -> String {
    format!("{}：{}", color_field_text(error.field), error.message)
}

fn color_field_text(field: ColorField) -> &'static str {
    match field {
        ColorField::RoiX => "ROI 横坐标 x",
        ColorField::RoiY => "ROI 纵坐标 y",
        ColorField::RoiWidth => "ROI 宽度 width",
        ColorField::RoiHeight => "ROI 高度 height",
        ColorField::TargetHDeg => "目标 HSV 色相 h_deg",
        ColorField::TargetS => "目标 HSV 饱和度 s",
        ColorField::TargetV => "目标 HSV 明度 v",
        ColorField::ToleranceHDeg => "HSV 容差色相 h_deg",
        ColorField::ToleranceS => "HSV 容差饱和度 s",
        ColorField::ToleranceV => "HSV 容差明度 v",
    }
}

fn config_load_failed_text(path: &std::path::Path, phase: ConfigLoadPhase) -> String {
    format!(
        "配置加载失败：{}。请检查文件后重新选择。文件：{}",
        load_phase_text(phase),
        path.display()
    )
}

fn load_phase_text(phase: ConfigLoadPhase) -> &'static str {
    match phase {
        ConfigLoadPhase::Open => "无法打开配置文件",
        ConfigLoadPhase::Read => "无法读取配置文件",
        ConfigLoadPhase::Decode => "配置文件格式无法解析",
    }
}

fn save_phase_text(phase: ConfigSavePhase) -> &'static str {
    match phase {
        ConfigSavePhase::Serialize => "生成配置内容时出错",
        ConfigSavePhase::WriteTemporaryFile => "写入临时文件时出错",
        ConfigSavePhase::ReplaceOriginal => "替换原配置文件时出错",
    }
}

fn config_invalid_text(location: &ConfigLocation, code: &str) -> String {
    format!(
        "配置无效：{}。请修正后重试。错误码：{code}",
        config_location_text(location)
    )
}

pub(super) fn config_location_text(location: &ConfigLocation) -> String {
    use edit::{DecisionErrorArea, ErrorTarget, StageErrorArea};
    match edit::error_target(location) {
        ErrorTarget::Root => "配置整体".into(),
        ErrorTarget::SchemeId => "scheme_id 字段".into(),
        ErrorTarget::Revision => "生产修订号字段".into(),
        ErrorTarget::Name => "方案名称字段".into(),
        ErrorTarget::Channels => "通道列表".into(),
        ErrorTarget::Channel { index, field } => {
            use crate::scheme::ChannelLocation;
            let field = match field {
                ChannelLocation::Self_ => "定义",
                ChannelLocation::ChannelId => "ID",
                ChannelLocation::DisplayName => "展示名",
                ChannelLocation::Stages => "阶段列表",
            };
            format!("第 {} 个通道的{field}", index.saturating_add(1))
        }
        ErrorTarget::Stage {
            channel_index,
            index,
            area,
        } => {
            let area = match area {
                StageErrorArea::Whole => "阶段定义",
                StageErrorArea::DisplayName => "显示名称字段",
                StageErrorArea::StageId => "stage_id 字段",
                StageErrorArea::OperatorId => "算子标识字段",
                StageErrorArea::Enabled => "启用状态字段",
                StageErrorArea::Parameters => "参数字段",
            };
            format!(
                "第 {} 个通道 · 第 {} 个阶段的{area}",
                channel_index.saturating_add(1),
                index.saturating_add(1)
            )
        }
        ErrorTarget::DecisionRule(area) => match area {
            DecisionErrorArea::Whole => "判定规则".into(),
            DecisionErrorArea::Kind => "判定规则类型".into(),
            DecisionErrorArea::Expression => "判定表达式".into(),
        },
    }
}

fn no_frame_text() -> String {
    "无可用帧：请确认摄像头正在采集并等待画面后重试".into()
}

fn busy_text() -> String {
    "检查繁忙：已有检查正在执行或取消，请稍后重试".into()
}

fn shutting_down_text() -> String {
    "系统正在关闭".into()
}

fn log_diagnostic(class: &str, code: Option<&str>, diagnostic: &str) {
    tracing::warn!(
        error_class = class,
        error_code = code,
        diagnostic,
        "GUI received business error"
    );
}

#[cfg(test)]
mod color_extraction_tests {
    use super::*;
    use crate::domain::id::StageId;

    #[test]
    fn extraction_error_classes_have_distinct_chinese_messages() {
        let responses = [
            ExtractColorTargetResponse::ShuttingDown,
            ExtractColorTargetResponse::DraftVersionConflict {
                expected: 1,
                actual: 2,
            },
            ExtractColorTargetResponse::StageNotFound(StageId::new("missing").unwrap()),
            ExtractColorTargetResponse::NoFrame,
            ExtractColorTargetResponse::ExtractionFailed(
                crate::application::authoring::ColorExtractionFailure::EmptyRasterizedRoi,
            ),
        ];
        let texts: Vec<_> = responses.iter().map(extract_color_response_text).collect();
        for (index, text) in texts.iter().enumerate() {
            assert!(
                text.chars()
                    .any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch))
            );
            assert!(!texts[..index].contains(text));
        }
    }
}

#[cfg(test)]
mod shape_extraction_tests {
    use super::*;
    use crate::domain::id::{OperatorId, StageId};

    #[test]
    fn every_structured_shape_failure_has_a_distinct_specific_chinese_reason() {
        assert_eq!(
            shape_extraction_response_text(&ExtractShapeTemplateResponse::ShuttingDown),
            shutting_down_text()
        );
        let responses = vec![
            ExtractShapeTemplateResponse::ShuttingDown,
            ExtractShapeTemplateResponse::InvalidMode(
                crate::app_controller::message::InvalidMode {
                    command: crate::app_controller::message::AppCommandKind::ExtractShapeTemplate,
                    actual: crate::app_controller::state::AppMode::Home,
                    expected: &[crate::app_controller::state::AppMode::EditMode],
                },
            ),
            ExtractShapeTemplateResponse::DraftVersionConflict {
                expected: 1,
                actual: 2,
            },
            ExtractShapeTemplateResponse::StageNotFound(StageId::new("missing").unwrap()),
            ExtractShapeTemplateResponse::OperatorMismatch {
                stage_id: StageId::new("shape").unwrap(),
                actual_operator_id: OperatorId::new("color_mean_match").unwrap(),
            },
            ExtractShapeTemplateResponse::InvalidRoi,
            ExtractShapeTemplateResponse::InvalidThresholds,
            ExtractShapeTemplateResponse::NoFrame,
            ExtractShapeTemplateResponse::NoEdges,
            ExtractShapeTemplateResponse::TooFewEdges,
            ExtractShapeTemplateResponse::TooManyEdges,
            ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ExtractShapeTemplateResponse::ExtractionFailed,
        ];
        let messages: Vec<_> = responses
            .iter()
            .map(shape_extraction_response_text)
            .collect();
        for (index, message) in messages.iter().enumerate() {
            assert!(
                message
                    .chars()
                    .any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch))
            );
            assert!(!messages[..index].contains(message));
            assert_ne!(message, "提取失败");
        }
    }
}

/// Labels shared by current and historical whole-workpiece results. Local
/// statuses never use these labels or infer a verdict from a stage match.
#[allow(dead_code)]
pub(super) mod workpiece {
    pub const PASS: &str = "整件合格";
    pub const FAIL: &str = "整件不合格";
    pub const NO_VERDICT: &str = "无整件结论";
    pub const PREVIOUS: &str = "上次结果";
    pub const RETEST: &str = "草稿已更改，请重新测试";
}
