import unittest

from gaming_inactive import validate_shared_image_chain
from prepare_gaming_inactive import core_package_versions


def image(name, digest, backing):
    return {"name": name, "sha256": digest, "virtual_size": 4096, "backing_file": backing}


class GamingInactiveImageChainTests(unittest.TestCase):
    def setUp(self):
        self.with_gaming = [
            image("with.qcow2", "with", "base.qcow2"),
            image("base.qcow2", "base", "artix.qcow2"),
            image("artix.qcow2", "artix", None),
        ]
        self.without_gaming = [
            image("without.qcow2", "without", "base.qcow2"),
            image("base.qcow2", "base", "artix.qcow2"),
            image("artix.qcow2", "artix", None),
        ]

    def test_accepts_sibling_variants_with_identical_backing_images(self):
        validate_shared_image_chain(self.with_gaming, self.without_gaming)

    def test_rejects_different_chain_depth(self):
        with self.assertRaisesRegex(ValueError, "equal QCOW2 chain depth"):
            validate_shared_image_chain(self.with_gaming, self.without_gaming[:-1])

    def test_rejects_any_different_parent_image(self):
        self.without_gaming[1] = image("base.qcow2", "different", "artix.qcow2")
        with self.assertRaisesRegex(ValueError, "identical backing images"):
            validate_shared_image_chain(self.with_gaming, self.without_gaming)

    def test_rejects_identical_top_layers(self):
        self.without_gaming[0] = image("copy.qcow2", "with", "base.qcow2")
        with self.assertRaisesRegex(ValueError, "identical top-layer"):
            validate_shared_image_chain(self.with_gaming, self.without_gaming)


class GamingInactivePackageStateTests(unittest.TestCase):
    def test_reads_core_versions_from_both_serial_boots(self):
        text = "\n".join((
            "RYNIT_CORE_PACKAGE rynit 0.1.0-58",
            "RYNIT_CORE_PACKAGE rynit-tools 0.1.0-58",
            "RYNIT_CORE_PACKAGE rynit-services 0.1.0-58",
        ))
        self.assertEqual(core_package_versions(text), {
            "rynit": "0.1.0-58",
            "rynit-tools": "0.1.0-58",
            "rynit-services": "0.1.0-58",
        })

    def test_rejects_missing_or_duplicate_core_version_markers(self):
        with self.assertRaisesRegex(ValueError, "incomplete"):
            core_package_versions("RYNIT_CORE_PACKAGE rynit 0.1.0-58")
        with self.assertRaisesRegex(ValueError, "duplicate rynit"):
            core_package_versions("\n".join((
                "RYNIT_CORE_PACKAGE rynit 0.1.0-58",
                "RYNIT_CORE_PACKAGE rynit 0.1.0-58",
                "RYNIT_CORE_PACKAGE rynit-tools 0.1.0-58",
                "RYNIT_CORE_PACKAGE rynit-services 0.1.0-58",
            )))


if __name__ == "__main__":
    unittest.main()
