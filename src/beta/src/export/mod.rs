use crate::ExportFormat;
use anyhow::Result;

pub mod progress;
mod video_command;
pub mod web;

pub async fn handle_export(format: ExportFormat) -> Result<()> {
    match format {
        ExportFormat::Web {
            input,
            output,
            theme,
            compress,
        } => web::export_web(input, output, theme, compress).await,
        ExportFormat::Video {
            input,
            output,
            fps,
            resolution,
            theme,
            optimize_web,
            font,
            progress,
        } => {
            video_command::export_video(
                input,
                output,
                fps,
                resolution,
                theme,
                optimize_web,
                font,
                progress,
            )
            .await
        }
    }
}
