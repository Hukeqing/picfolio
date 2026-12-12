-- Preserve each existing dispatch job's execution settings and add pacing defaults.
UPDATE jobs SET execution_config=json_set(execution_config, '$.telegram_pacing', json('{"chat_interval_ms":4000,"bot_interval_ms":100,"max_chat_interval_ms":60000,"retry_margin_ms":1000,"recovery_successes":20}'))
WHERE kind='dispatch_events' AND execution_config IS NOT NULL AND json_type(execution_config, '$.telegram_pacing') IS NULL;
