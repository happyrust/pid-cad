from unittest.mock import patch
import math
import struct

import pytest
from engineering import decode_connections


def cluster(origin=(0.1, 0.2), sheet=6):
    base = bytearray(50)
    struct.pack_into("<dd", base, 22, *origin)
    point = bytearray(40)
    struct.pack_into("<II", point, 6, 24, sheet)
    struct.pack_into("<dd", point, 24, 0.101, 0.204)
    attr = bytearray(40)
    struct.pack_into("<I", attr, 18, 24)
    attr[24:38] = b"_ConnectPoint\0"
    return [(189, base), (94, point), (137, attr)]


def test_cluster_only_source_and_nonzero_origin():
    meta = {"Type": 2, "AngleCount": 1, "A1": math.pi, "MaxConnectedLines": 1, "ForeignKey": 1}
    with patch("engineering.attributes", return_value=meta):
        origin, ports, page = decode_connections([("PSMcluster0", cluster())], {245}, 1)
        assert (origin, page) == ([100.0, 200.0], 6)
        assert ports[0]["at"] == [1.0, 4.0] and ports[0]["angles"] == [180.0]
        assert ports[0]["direction"] == "unknown"
        with pytest.raises(ValueError):
            decode_connections([("PSMcluster0", cluster() + cluster()[1:])], {245}, 1)
        with pytest.raises(ValueError):
            decode_connections([("PSMcluster0", cluster()[1:])], {245}, 1)
        with pytest.raises(ValueError):
            decode_connections([("PSMcluster0", cluster())], {245}, 0)


def test_multiview_label_retains_origin_without_creating_ports():
    origin, ports, page = decode_connections([("PSMcluster1",cluster()[:1])], {14,18}, 0)
    assert origin == [100.0, 200.0] and not ports and page is None
    with pytest.raises(ValueError):
        decode_connections([("PSMcluster1",cluster()[:1])], {14,18}, 1)
