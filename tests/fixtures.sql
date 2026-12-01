\set ON_ERROR_STOP on

INSERT INTO nests (uuid, author, name)
VALUES ('10000000-0000-4000-8000-000000000000', 'verification', 'Idle verification');

INSERT INTO nest_eggs (uuid, nest_uuid, author, name, config_files, config_startup, config_stop,
                       config_script, startup_commands, features, docker_images, file_denylist)
SELECT ('20000000-0000-4000-8000-00000000000' || n)::uuid,
       '10000000-0000-4000-8000-000000000000', 'verification', 'Test Egg ' || n,
       '[]', '{}', '{"type":"command","value":"stop"}',
       '{"container":"test","entrypoint":"bash","content":""}', '{}', '{}', '{}', '{}'
FROM generate_series(1, 3) AS n;

INSERT INTO servers (uuid, uuid_short, node_uuid, owner_uuid, egg_uuid, name, memory, swap, disk, cpu,
                     pinned_cpus, startup, image, auto_kill)
SELECT ('30000000-0000-4000-8000-00000000000' || n)::uuid, n,
       (SELECT uuid FROM nodes WHERE name = 'idle-fixture-node'),
       (SELECT uuid FROM users WHERE username = 'idleowner'),
       ('20000000-0000-4000-8000-00000000000' || CASE WHEN n = 8 THEN 2 WHEN n = 9 THEN 3 ELSE 1 END)::uuid,
       'Fixture ' || n, 1024, 0, 1000, 100, '{}', 'java', 'test', '{"enabled":false,"seconds":30}'
FROM generate_series(1, 9) AS n;

INSERT INTO node_allocations (uuid, node_uuid, ip, port)
SELECT ('40000000-0000-4000-8000-00000000000' || n)::uuid,
       (SELECT uuid FROM nodes WHERE name = 'idle-fixture-node'), '127.0.0.1', 18560 + n
FROM generate_series(1, 9) AS n;

INSERT INTO server_allocations (uuid, server_uuid, allocation_uuid)
SELECT ('50000000-0000-4000-8000-00000000000' || n)::uuid,
       ('30000000-0000-4000-8000-00000000000' || n)::uuid,
       ('40000000-0000-4000-8000-00000000000' || n)::uuid
FROM generate_series(1, 9) AS n;

UPDATE servers SET allocation_uuid = ('50000000-0000-4000-8000-00000000000' || uuid_short)::uuid
WHERE name LIKE 'Fixture %';

INSERT INTO server_subusers (server_uuid, user_uuid, permissions, ignored_files)
SELECT ('30000000-0000-4000-8000-00000000000' || n)::uuid, uuid,
       CASE WHEN n = 1 THEN ARRAY['settings.minecraft-idle']
            ELSE ARRAY['settings.minecraft-idle', 'control.stop'] END, '{}'
FROM users CROSS JOIN (VALUES (1), (6)) AS cases(n) WHERE username = 'idlesubuser';
