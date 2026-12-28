package ro.athena;

import java.net.InetAddress;
import java.util.List;
import java.util.Set;

import ro.athena.check.Test;
import static ro.athena.check.Assert.*;

public class AdbDiscoveryTest {
    @Test public void onlyLocalWifiAnnouncementsQualifyAndIpv4WinsRegardlessOfOrder() throws Exception {
        InetAddress other = InetAddress.getByName("192.0.2.2");
        InetAddress ipv6 = InetAddress.getByName("2001:db8::1");
        InetAddress wifi = InetAddress.getByName("192.0.2.1");
        Set<InetAddress> local = Set.of(ipv6, wifi);
        assertEquals(wifi, AdbDiscovery.preferred(List.of(other, ipv6, wifi), local));
        assertEquals(wifi, AdbDiscovery.preferred(List.of(wifi, other, ipv6), local));
        assertEquals(ipv6, AdbDiscovery.preferred(List.of(other, ipv6), local));
        assertNull(AdbDiscovery.preferred(List.of(other), local));
        assertNull(AdbDiscovery.preferred(List.of(wifi), Set.of()));
    }

    @Test public void nonDialableAddressesAreNeverOfferedEvenWhenLocal() throws Exception {
        for (String value : List.of("127.0.0.1", "::1", "0.0.0.0", "fe80::1", "169.254.1.1", "224.0.0.1")) {
            InetAddress ip = InetAddress.getByName(value);
            assertNull(AdbDiscovery.preferred(List.of(ip), Set.of(ip)));
        }
    }

    @Test public void clipboardContainsOneDialableEndpointNotACommandOrTunnelList() {
        assertEquals("192.0.2.1:41234", new AdbDiscovery.Found("192.0.2.1", 41234).endpoint());
        assertEquals("[2001:db8::1]:41234", new AdbDiscovery.Found("2001:db8::1", 41234).endpoint());
    }

    @Test public void thePhoneIsAskedOnlyWithWifiAndTheSwitchNotReportedOff() throws Exception {
        InetAddress wifi = InetAddress.getByName("192.0.2.1");
        int[] probes = {0};
        java.util.function.IntSupplier probe = () -> {
            probes[0]++;
            return 41234;
        };
        assertNull(AdbDiscovery.local(Set.of(), 1, probe));
        assertNull(AdbDiscovery.local(Set.of(wifi), 0, probe));
        assertEquals(0, probes[0]);
        assertEquals("192.0.2.1:41234", AdbDiscovery.local(Set.of(wifi), 1, probe).endpoint());
        assertEquals("192.0.2.1:41234", AdbDiscovery.local(Set.of(wifi), -1, probe).endpoint());
        assertEquals(2, probes[0]);
        assertNull(AdbDiscovery.local(Set.of(wifi), 1, () -> 0));
    }
}
