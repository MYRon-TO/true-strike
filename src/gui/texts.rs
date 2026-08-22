use super::*;

use crate::{
    app_controller::snapshot::ForegroundOperation,
    inspection::result::InspectionError,
    scheme::{ConfigLoadPhase, ConfigLocation, ConfigSavePhase},
};

pub(super) fn camera_status_text(status: CameraStatus) -> &'static str {
    match status {
        CameraStatus::Starting => "启动中",
        CameraStatus::Capturing => "采集中",
        CameraStatus::Stopping => "停止中",
        CameraStatus::Stopped => "已停止",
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
        ForegroundOperation::EnteringEditMode => "正在进入编辑模式",
        ForegroundOperation::EnteringProductionMode => "正在进入生产模式",
        ForegroundOperation::ReturningHome => "正在返回主页",
        ForegroundOperation::ModifyingDraft => "正在修改草稿",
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
        StartTestInspectionResponse::NoFrame => no_frame_text(),
        StartTestInspectionResponse::Busy(_) => busy_text(),
    }
}

pub(super) fn enter_response_text(response: &EnterProductionModeResponse) -> String {
    match response {
        EnterProductionModeResponse::EnteredProductionMode(_) => "已进入生产模式".into(),
        EnterProductionModeResponse::ShuttingDown => shutting_down_text(),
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
    }
}

pub(super) fn inspection_response_text(response: &StartProductionInspectionResponse) -> String {
    match response {
        StartProductionInspectionResponse::InspectionAccepted(_) => "生产检查已开始".into(),
        StartProductionInspectionResponse::ShuttingDown => shutting_down_text(),
        StartProductionInspectionResponse::InvalidMode(_) => "当前模式无法执行生产检查".into(),
        StartProductionInspectionResponse::NoFrame => no_frame_text(),
        StartProductionInspectionResponse::Busy(_) => busy_text(),
    }
}

pub(super) fn modify_error_text(response: &ModifyDraftResponse) -> String {
    match response {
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

pub(super) fn presentation_outcome_text(presentation: &InspectionPresentation) -> String {
    let kind = match edit::presentation_kind(presentation) {
        InspectionKind::Test => "测试检查",
        InspectionKind::Production => "生产检查",
    };
    match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => match output.decision {
            InspectionDecision::Pass => {
                format!(
                    "最近检查：{kind}\n结果：通过\n测量明细：{:?}",
                    output.measurements
                )
            }
            InspectionDecision::Fail => format!(
                "最近检查：{kind}\n结果：不通过\n测量明细：{:?}\n缺陷明细：{:?}",
                output.measurements, output.defects
            ),
        },
        InspectionPresentationOutcome::Failed(error) => {
            let (summary, code) = inspection_error_summary(error);
            format!("最近检查：{kind}\n结果：执行失败\n原因：{summary}\n错误码：{code}")
        }
    }
}

fn inspection_error_summary(error: &InspectionError) -> (&'static str, &str) {
    match error {
        InspectionError::OperatorExecutionFailed { code, .. } => {
            ("阶段算子执行失败，请检查阶段参数后重试", code)
        }
        InspectionError::DecisionEvaluationFailed { code, .. } => {
            ("判定规则执行失败，请检查判定规则后重试", code)
        }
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

fn config_location_text(location: &ConfigLocation) -> String {
    use edit::{DecisionErrorArea, ErrorTarget, StageErrorArea};
    match edit::error_target(location) {
        ErrorTarget::Root => "配置整体".into(),
        ErrorTarget::SchemeId => "scheme_id 字段".into(),
        ErrorTarget::Revision => "生产修订号字段".into(),
        ErrorTarget::Name => "方案名称字段".into(),
        ErrorTarget::Stages => "阶段列表".into(),
        ErrorTarget::Stage { index, area } => {
            let area = match area {
                StageErrorArea::Whole => "阶段定义",
                StageErrorArea::StageId => "stage_id 字段",
                StageErrorArea::OperatorId => "算子标识字段",
                StageErrorArea::Enabled => "启用状态字段",
                StageErrorArea::Parameters => "参数字段",
            };
            format!("第 {} 个阶段的{area}", index.saturating_add(1))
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
