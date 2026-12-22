package id.alirin.torrent.ui.screens.rss

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RssViewModelTest {

    private fun form(
        url: String = "https://example.org/feed.xml",
        interval: Int = 15,
        include: String = "",
        exclude: String = "",
    ) = RssFeedForm(
        url = url,
        intervalMin = interval,
        includeRegex = include,
        excludeRegex = exclude,
    )

    @Test
    fun valid_form_passes() {
        assertNull(RssViewModel.validate(form()))
        assertNull(RssViewModel.validate(form(include = "1080p|x265", exclude = "cam.*rip")))
    }

    @Test
    fun invalid_regex_is_rejected_with_friendly_error() {
        assertEquals(RssViewModel.ERROR_REGEX, RssViewModel.validate(form(include = "([unclosed")))
        assertEquals(RssViewModel.ERROR_REGEX, RssViewModel.validate(form(exclude = "*bad")))
    }

    @Test
    fun interval_below_five_minutes_is_rejected() {
        assertEquals(RssViewModel.ERROR_INTERVAL, RssViewModel.validate(form(interval = 4)))
        assertEquals(RssViewModel.ERROR_INTERVAL, RssViewModel.validate(form(interval = 0)))
        assertNull(RssViewModel.validate(form(interval = 5)))
    }

    @Test
    fun url_must_be_http_https() {
        assertEquals(RssViewModel.ERROR_URL, RssViewModel.validate(form(url = "")))
        assertEquals(RssViewModel.ERROR_URL, RssViewModel.validate(form(url = "ftp://example.org")))
        assertEquals(RssViewModel.ERROR_URL, RssViewModel.validate(form(url = "not a url")))
    }
}
