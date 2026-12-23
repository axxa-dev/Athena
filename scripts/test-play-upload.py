#!/usr/bin/env python3
import contextlib
import hashlib
import importlib.util
import io
import os
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location('play_upload', Path(__file__).with_name('play-upload.py'))
PLAY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PLAY)
THIS, OTHER = b'aab', b'another build'


class GooglePlay:
    """The edits API as far as the upload uses it: changes count only once their edit is committed."""

    def __init__(self, tracks, bundles, uploads=75):
        self.tracks, self.bundles, self.uploads = dict(tracks), dict(bundles), uploads
        self.pending, self.sent, self.commits, self.open = {}, 0, 0, 0

    def call(self, method, url, body=None):
        path = url.split('/edits', 1)[1].split('?')[0]
        if method == 'POST' and path == '':
            self.pending, self.open = {}, self.open + 1
            return {'id': 'e'}
        if path.endswith(':validate'):
            return {}
        if path.endswith(':commit'):
            self.tracks.update(self.pending)
            self.commits, self.open = self.commits + 1, self.open - 1
            return {}
        if path.endswith('/bundles'):
            if method == 'GET':
                return {'bundles': [{'versionCode': code, 'sha256': hashlib.sha256(content).hexdigest()}
                                    for code, content in self.bundles.items()]}
            content = body.read()
            self.sent += 1
            self.bundles[self.uploads] = content
            return {'versionCode': self.uploads, 'sha256': hashlib.sha256(content).hexdigest()}
        if '/tracks/' in path:
            track = path.rsplit('/', 1)[1]
            if method == 'PUT':
                entry = body['releases'][0]
                self.pending[track] = [(int(code), entry['status']) for code in entry['versionCodes']]
                return {}
            return {'releases': [{'versionCodes': [str(code)], 'status': status}
                                 for code, status in self.tracks.get(track, [])]}
        if method == 'DELETE':
            self.open -= 1
            return {}
        raise AssertionError((method, url))


class Upload(unittest.TestCase):
    def deploy(self, play, mode='internal-alpha', build='75'):
        with tempfile.NamedTemporaryFile(delete=False) as bundle:
            bundle.write(THIS)
        self.addCleanup(os.unlink, bundle.name)
        with contextlib.redirect_stdout(io.StringIO()):
            PLAY.release(play.call, bundle.name, build, f'0.1.0-pre.{build}', mode)

    def test_a_new_build_reaches_its_tracks_and_repeating_it_changes_nothing(self):
        play = GooglePlay({'internal': [(74, 'completed')]}, {74: OTHER})
        self.deploy(play)
        self.assertEqual(play.tracks, {'internal': [(75, 'completed')], 'alpha': [(75, 'draft')]})
        self.deploy(play)
        self.assertEqual((play.sent, play.commits, play.open), (1, 1, 0))

    def test_a_draft_is_completed_when_testers_are_asked_for(self):
        play = GooglePlay({}, {})
        self.deploy(play, 'draft-internal')
        self.assertEqual(play.tracks, {'internal': [(75, 'draft')]})
        self.deploy(play)
        self.assertEqual(play.tracks, {'internal': [(75, 'completed')], 'alpha': [(75, 'draft')]})
        self.assertEqual((play.sent, play.commits), (1, 2))

    def test_a_completed_build_is_not_turned_back_into_a_draft(self):
        play = GooglePlay({'internal': [(75, 'completed')]}, {75: THIS})
        self.deploy(play, 'draft-internal')
        self.assertEqual((play.sent, play.commits, play.open), (0, 0, 0))

    def test_another_bundle_of_the_same_number_is_not_spread(self):
        play = GooglePlay({'internal': [(75, 'completed')]}, {75: OTHER})
        with self.assertRaises(SystemExit):
            self.deploy(play)
        self.assertEqual((play.sent, play.commits, play.open), (0, 0, 0))

    def test_an_older_build_never_replaces_a_newer_one(self):
        play = GooglePlay({'internal': [(74, 'completed')], 'alpha': [(76, 'completed')]}, {76: OTHER})
        with self.assertRaises(SystemExit):
            self.deploy(play)
        self.assertEqual((play.sent, play.commits, play.open), (0, 0, 0))

    def test_a_bundle_of_another_build_is_not_committed(self):
        play = GooglePlay({}, {}, uploads=74)
        with self.assertRaises(ValueError):
            self.deploy(play)
        self.assertEqual((play.commits, play.open), (0, 0))


if __name__ == '__main__':
    unittest.main()
