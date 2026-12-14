package com.warpstation.app.update

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GitHubReleaseUpdaterTest {
    @Test
    fun parseSemverHandlesPrefixesAndSuffixes() {
        assertEquals(Triple(0L, 2L, 0L), GitHubReleaseUpdater.parseSemver("v0.2.0"))
        assertEquals(Triple(1L, 4L, 9L), GitHubReleaseUpdater.parseSemver("1.4.9-rc1+build7"))
        assertEquals(Triple(2L, 1L, 0L), GitHubReleaseUpdater.parseSemver("V2.1"))
        assertNull(GitHubReleaseUpdater.parseSemver("invalid"))
    }

    @Test
    fun isNewerVersionComparesMajorMinorPatch() {
        assertTrue(GitHubReleaseUpdater.isNewerVersion("0.2.0", "v0.2.1"))
        assertTrue(GitHubReleaseUpdater.isNewerVersion("0.2.9", "0.3.0"))
        assertTrue(GitHubReleaseUpdater.isNewerVersion("0.9.9", "1.0.0"))
        assertFalse(GitHubReleaseUpdater.isNewerVersion("0.2.1", "v0.2.1"))
        assertFalse(GitHubReleaseUpdater.isNewerVersion("0.3.0", "0.2.9"))
    }

    @Test
    fun parseSha256SumsExtractsNormalizedHexEntries() {
        val sample = """
            # generated checksums
            e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  warp-station-windows-x64.zip
            0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF *dist/WarpStation-android.apk
            deadbeef  bad-hash.txt
        """.trimIndent()

        val parsed = GitHubReleaseUpdater.parseSha256Sums(sample)
        assertEquals(
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            parsed["warp-station-windows-x64.zip"],
        )
        assertEquals(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            parsed["warpstation-android.apk"],
        )
        assertFalse(parsed.containsKey("bad-hash.txt"))
    }
}
