terraform {
  required_version = ">= 1.5"
}

module "network" {
  source      = "../../modules/network"
  environment = "staging"
}

module "ingest" {
  source      = "../../modules/ingest"
  environment = "staging"
}

module "metadata" {
  source      = "../../modules/metadata"
  environment = "staging"
}

module "dashboard" {
  source      = "../../modules/dashboard"
  environment = "staging"
}

module "registry" {
  source      = "../../modules/registry"
  environment = "staging"
}

module "identity" {
  source      = "../../modules/identity"
  environment = "staging"
}

module "kms" {
  source      = "../../modules/kms"
  environment = "staging"
}
