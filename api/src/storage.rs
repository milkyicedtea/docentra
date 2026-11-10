use std::time::Duration;

use anyhow::Result;
use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region};
use aws_sdk_s3::presigning::PresigningConfig;
use aws_sdk_s3::Client;

use crate::config::Config;

#[derive(Clone)]
pub struct Storage {
    client: Client,
    bucket: String,
}

#[derive(Debug, Clone)]
pub struct Head {
    pub size: i64,
    pub content_type: Option<String>,
}

impl Storage {
    pub fn from_config(config: &Config) -> Self {
        let s3 = aws_sdk_s3::Config::builder()
            .behavior_version(BehaviorVersion::latest())
            .region(Region::new(config.s3_region.clone()))
            .endpoint_url(config.s3_endpoint.clone())
            .credentials_provider(Credentials::new(
                config.s3_access_key.clone(),
                config.s3_secret_key.clone(),
                None,
                None,
                "static",
            ))
            .force_path_style(true)
            .build();
        Self {
            client: Client::from_conf(s3),
            bucket: config.s3_bucket.clone(),
        }
    }

    pub async fn ensure_bucket(&self) -> Result<()> {
        match self.client.head_bucket().bucket(&self.bucket).send().await {
            Ok(_) => Ok(()),
            Err(_) => {
                self.client
                    .create_bucket()
                    .bucket(&self.bucket)
                    .send()
                    .await?;
                Ok(())
            }
        }
    }

    pub async fn presign_put(&self, key: &str, content_type: &str) -> Result<String> {
        let presigning = PresigningConfig::expires_in(Duration::from_secs(15 * 60))?;
        let request = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(key)
            .content_type(content_type)
            .presigned(presigning)
            .await?;
        Ok(request.uri().to_string())
    }

    pub async fn presign_get(&self, key: &str) -> Result<String> {
        let presigning = PresigningConfig::expires_in(Duration::from_secs(5 * 60))?;
        let request = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(key)
            .presigned(presigning)
            .await?;
        Ok(request.uri().to_string())
    }

    pub async fn head(&self, key: &str) -> Result<Option<Head>> {
        match self
            .client
            .head_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await
        {
            Ok(output) => Ok(Some(Head {
                size: output.content_length().unwrap_or_default(),
                content_type: output.content_type().map(str::to_owned),
            })),
            Err(error) => {
                if let Some(service_error) = error.as_service_error() {
                    if service_error.is_not_found() {
                        return Ok(None);
                    }
                }
                Err(error.into())
            }
        }
    }

    pub async fn delete(&self, key: &str) -> Result<()> {
        self.client
            .delete_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await?;
        Ok(())
    }
}

/// Keys are opaque and never derived from client input.
pub fn storage_key(
    assignment_id: uuid::Uuid,
    submission_id: uuid::Uuid,
    file_id: uuid::Uuid,
) -> String {
    format!("assignments/{assignment_id}/submissions/{submission_id}/{file_id}")
}
