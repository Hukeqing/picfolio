ALTER TABLE intakes ADD COLUMN origin_device_id TEXT;

CREATE INDEX idx_intakes_origin_device_id ON intakes(origin_device_id);
