use crate::{
    common::response::KError,
    service::crawler_service::CrawlerService,
    worker::{JobContext, JobHandler, JobStep},
};
pub struct CrawlerJobHandler {
    pub crawler: CrawlerService,
}
impl JobHandler for CrawlerJobHandler {
    fn kind(&self) -> &'static str {
        "crawler"
    }
    fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
        self.crawler.execute(&context).map(JobStep::Reschedule)
    }
}
