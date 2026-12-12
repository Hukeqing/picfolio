ALTER TABLE tags ADD COLUMN merged_into_id INTEGER REFERENCES tags(id);
