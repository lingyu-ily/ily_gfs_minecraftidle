CREATE TABLE ily_gfs_minecraftidle_config (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    idle_minutes integer NOT NULL DEFAULT 15 CHECK (idle_minutes BETWEEN 1 AND 1440),
    egg_uuids uuid[] NOT NULL DEFAULT '{}',
    revision bigint NOT NULL DEFAULT 0
);

INSERT INTO ily_gfs_minecraftidle_config DEFAULT VALUES;

CREATE TABLE ily_gfs_minecraftidle_preferences (
    server_uuid uuid PRIMARY KEY REFERENCES servers(uuid) ON DELETE CASCADE,
    enabled boolean NOT NULL DEFAULT true,
    revision bigint NOT NULL DEFAULT 0,
    last_stop_attempt_at timestamptz
);
