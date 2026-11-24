use async_trait::async_trait;
use axum::extract::Multipart;
use axum::extract::multipart::MultipartError;
use axum::http::StatusCode;

use crate::application::ports::UploadSource;
use crate::domain::attachment::{UploadedFile, content_type_or_default, display_file_name};
use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};

use super::headers::MULTIPART_FILE_FIELD;

pub struct MultipartUpload {
    multipart: Option<Result<Multipart, Failure>>,
    max_bytes: usize,
}

impl MultipartUpload {
    pub fn new(multipart: Result<Multipart, Failure>, max_bytes: usize) -> Self {
        Self {
            multipart: Some(multipart),
            max_bytes,
        }
    }
}

fn multipart_failure(error: &MultipartError) -> Failure {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        Failure::new(ErrorCode::RequestBodyTooLarge)
    } else {
        Failure::new(ErrorCode::RequestInvalidMultipart)
    }
}

#[async_trait]
impl UploadSource for MultipartUpload {
    async fn next_file(&mut self) -> DomainResult<Option<UploadedFile>> {
        let multipart = match self.multipart.as_mut() {
            Some(Ok(multipart)) => multipart,
            Some(Err(_)) => {
                let failure = self.multipart.take().and_then(Result::err);
                return Err(failure.unwrap_or(Failure::new(ErrorCode::RequestInvalidMultipart)));
            }
            None => return Ok(None),
        };
        while let Some(mut field) = multipart
            .next_field()
            .await
            .map_err(|error| multipart_failure(&error))?
        {
            if field.name() != Some(MULTIPART_FILE_FIELD) {
                continue;
            }
            let file_name = display_file_name(field.file_name().unwrap_or_default());
            let content_type = content_type_or_default(field.content_type());
            let mut bytes: Vec<u8> = Vec::new();
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|error| multipart_failure(&error))?
            {
                if bytes.len() + chunk.len() > self.max_bytes {
                    return Err(Failure::new(ErrorCode::AttachmentTooLarge)
                        .with(ErrorParam::FileName, &file_name)
                        .with(ErrorParam::Max, self.max_bytes));
                }
                bytes.extend_from_slice(&chunk);
            }
            return Ok(Some(UploadedFile {
                file_name,
                content_type,
                bytes,
            }));
        }
        Ok(None)
    }
}
